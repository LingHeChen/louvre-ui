(() => {
  'use strict';
  const root=document.getElementById('louvre');
  const config=JSON.parse(document.getElementById('louvre-config').textContent);
  if (config.revision) {
    const poll=async()=>{
      try {
        const reply=await fetch('./_louvre/revision',{cache:'no-store'});
        if (reply.ok && Number(await reply.text())!==config.revision) return location.reload();
      } catch { /* The developer may be restarting the preview server. */ }
      setTimeout(poll,600);
    };
    setTimeout(poll,600);
  }
  const theme=matchMedia('(prefers-color-scheme: dark)');
  const reduced=matchMedia('(prefers-reduced-motion: reduce)');
  function viewport() {
    const css=getComputedStyle(document.documentElement);
    const insets=['top','right','bottom','left'].map(edge=>parseFloat(css.getPropertyValue('--lv-inset-'+edge)) || 0);
    return {width:document.documentElement.clientWidth,height:innerHeight,
      scale:devicePixelRatio || 1,theme:theme.matches?'dark':'light',insets};
  }
  let seq=0, done=0, engine, workerURL, watchdog, failed=false, ready=false;
  function report(message) {
    if (failed) return;
    failed=true;
    engine?.terminate();
    clearTimeout(watchdog);
    document.getElementById('louvre-loading')?.remove();
    root.setAttribute('aria-busy','false');
    const error=document.createElement('pre');
    error.id='louvre-error';
    error.setAttribute('role','alert');
    error.textContent='Louvre UI\n'+String(message);
    root.replaceChildren(error);
    console.error(message);
  }
  function watch() {
    clearTimeout(watchdog);
    watchdog=setTimeout(()=>report('The Luau worker did not respond.'), ready ? 12000 : 45000);
  }
  function send(op,id,value,extra,detail,insets) {
    if (failed) return seq;
    if (seq===done) watch();
    engine.postMessage({op,id,value,extra,detail,insets,seq:++seq});
    return seq;
  }
  const renderer=createRenderer(root,config,send);
  const resize=()=>{
    const v=viewport();
    send('resize',v.width,v.height,v.scale,v.theme,v.insets);
  };
  async function clipboard(op,key,value) {
    try {
      if (!config.clipboard) throw Error('clipboard requires [permissions] clipboard = true');
      const write=op==='clipboard.write';
      if (!write) {
        if (!navigator.clipboard?.readText) throw Error('Clipboard read unavailable');
        send('result',key,await navigator.clipboard.readText());
        return;
      }
      if (typeof value!=='string') throw Error('Clipboard text required');
      let ok=false;
      if (navigator.clipboard?.writeText) {
        try {await navigator.clipboard.writeText(value);ok=true;} catch { /* try selected text */ }
      }
      if (!ok) {
        const active=document.activeElement;
        const field=document.createElement('textarea');
        field.value=value;
        field.style.cssText='position:fixed;top:0;opacity:0;pointer-events:none';
        (root.querySelector('dialog[open]') || document.body).append(field);
        try {field.select();ok=document.execCommand('copy');}
        finally {field.remove();active?.focus({preventScroll:true});}
      }
      if (!ok) throw Error('The browser denied clipboard access');
      send('result',key,true);
    } catch(error) {send('result',key,null,String(error.message));}
  }
  function action({op,a,b}) {
    switch (op) {
      case 'focus':renderer.focus(a,b);break;
      case 'scroll':renderer.nodes.get(a)?.scrollIntoView({block:'start',behavior:b&&!reduced.matches?'smooth':'instant'});break;
      case 'navigate':
        if (typeof a!=='string' || !a.startsWith('#')) throw Error('Expected a fragment');
        if (a!==location.hash) history[b==='replace'?'replaceState':'pushState'](null,'',a);
        break;
      case 'back':history.back();break;
      case 'title':document.title=String(a);break;
      case 'download': {
        const url=URL.createObjectURL(new Blob([String(b)],{type:'text/plain;charset=utf-8'}));
        const link=document.createElement('a');
        link.href=url;link.download=String(a).replace(/[\\/\x00-\x1f]/g,'_');
        (root.querySelector('dialog[open]') || document.body).append(link);
        link.click();link.remove();
        setTimeout(()=>URL.revokeObjectURL(url),30000);
        break;
      }
      case 'log':console[['warn','info','debug','error'].includes(a)?a:'log'](b);break;
      case 'clipboard.read':case 'clipboard.write':clipboard(op,a,b);break;
      default:throw Error('Unknown browser action '+op);
    }
  }
  let section, scheduled;
  function scroll() {
    if (scheduled) return;
    scheduled=requestAnimationFrame(()=>{
      scheduled=0;
      const sections=[...root.querySelectorAll('[data-section]')].filter(n=>!n.hidden);
      if (!sections.length) return;
      const end=scrollY + innerHeight >= document.documentElement.scrollHeight-2;
      const active=end ? sections.at(-1) : sections.filter(n=>n.getBoundingClientRect().top<Math.min(180,innerHeight*.33)).at(-1);
      const id=active?.dataset.control;
      if (id && id!==section) {section=id;send('section',id);}
    });
  }
  async function start() {
    if (config.worker.gzip) {
      if (!globalThis.DecompressionStream) throw Error('Opening an offline Louvre app requires gzip DecompressionStream. Try a newer browser or use a hosted build.');
      const parts=await Promise.all(config.worker.gzip.map(encoded=>{
        const data=Uint8Array.from(atob(encoded),ch=>ch.charCodeAt(0));
        return new Response(new Blob([data]).stream().pipeThrough(new DecompressionStream('gzip'))).blob();
      }));
      workerURL=URL.createObjectURL(new Blob(parts,{type:'text/javascript'}));
      delete config.worker.gzip;
    }
    document.getElementById('louvre-config').remove();
    engine=new Worker(workerURL || config.worker.path);
    engine.onerror=e=>report(e.message || 'Unable to load the Web worker. Serve the Web directory over HTTP(S), or use --single-file.');
    engine.onmessage=({data})=>{
      try {
        if (data.error) return report(data.error);
        if (data.running) return watch();
        done=data.seq;
        clearTimeout(watchdog);
        if (done<seq) watch();
        renderer.paint(data.frame,done);
        if (!ready) {
          ready=true;
          document.getElementById('louvre-loading')?.remove();
          root.setAttribute('aria-busy','false');
          if (workerURL) URL.revokeObjectURL(workerURL);
          // Let window.on("resize") subscribers receive their first bounds after mount.
          resize();
        }
        Object.values(data.frame.info.commands).forEach(action);
        if (data.frame.root) scroll();
      } catch(error) {report(error.stack || error.message);}
    };
    const initial=viewport();
    engine.postMessage({op:'init',...initial,seq:++seq,locale:navigator.language,
      base:/^https?:$/.test(location.protocol)?location.origin+location.pathname:'',hash:location.hash});
    watch();
    let resizeTicket;
    addEventListener('resize',()=>{
      cancelAnimationFrame(resizeTicket);
      resizeTicket=requestAnimationFrame(resize);
    });
    theme.addEventListener('change',resize);
    addEventListener('hashchange',()=>send('hashchange',location.hash));
    addEventListener('focus',()=>send('focus',true));
    addEventListener('blur',()=>send('focus',false));
    addEventListener('scroll',scroll,{passive:true});
    addEventListener('pagehide',e=>{if (!e.persisted && !failed) engine.postMessage({op:'dispose'});});
  }
  start().catch(error=>report(error.message));
})();
