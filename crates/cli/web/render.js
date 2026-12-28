// Browser backend for the same frozen node descriptions consumed by GPUI.
// All application content enters through text nodes and allowlisted properties.
function createRenderer(root, config, send) {
  const ns = 'http://www.w3.org/2000/svg';
  const svg = tag => document.createElementNS(ns, tag);
  const el = tag => document.createElement(tag);
  const number = (n, fallback = 0) => Number.isFinite(n) ? n : fallback;
  const px = n => number(n) + 'px';
  const color = (s, fallback = '') => typeof s === 'string' && /^#[0-9a-f]{6}([0-9a-f]{2})?$/i.test(s) ? s : fallback;
  const text = (v, fallback = '') => typeof v === 'string' || typeof v === 'number' ? String(v) : fallback;
  const children = node => Object.keys(node || {}).filter(k => /^[1-9]\d*$/.test(k)).map(k => node[k]);
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  const nodes = new Map();
  const pages = new WeakMap();
  const actions = new Set(['Button','Tab','Checkbox','Toggle']);
  const types = {Div:'div',Text:'span',Button:'button',Tab:'button',Toggle:'button',Checkbox:'button',
    Image:'img',Input:'input',Slider:'input',Progress:'progress',Canvas:'svg',Table:'div',VirtualList:'div'};
  const blocks = new Set(['main','section','nav','header','footer','aside','figure','figcaption','article','dialog','div','ol','ul','li','pre','code']);
  const inline = new Set(['span','p','h1','h2','h3','h4','h5','h6','code','pre','kbd','strong','em','small','output','samp','time','figcaption']);
  const layout = ['padding','margin','gap','width','height','top','left','border_width','border_radius','font_size'];
  const webStyle = new Set(('display align_self align_items justify_content justify_self flex_direction flex_wrap flex_shrink flex_basis flex_grow '+
    'grid_template_columns grid_template_rows grid_column grid_row grid_auto_rows place_items row_gap column_gap '+
    'width height min_width min_height max_width max_height aspect_ratio object_fit object_position '+
    'top right bottom left inset position z_index overflow overflow_x overflow_y overscroll_behavior scroll_margin_top scroll_padding_top '+
    'margin margin_inline margin_block margin_top margin_right margin_bottom margin_left padding padding_inline padding_block padding_top padding_right padding_bottom padding_left '+
    'border_top border_right border_bottom border_left border_radius border_style outline_offset '+
    'font_size font_weight font_style font_family font_variant_numeric letter_spacing line_height text_align text_wrap text_decoration '+
    'text_overflow white_space word_break overflow_wrap vertical_align user_select pointer_events cursor transform transform_origin').split(' '));
  const unitless = new Set(['z_index','font_weight','line_height','flex_shrink','flex_grow','grid_column','grid_row','aspect_ratio']);
  const attr = (node, key, value) => {
    if (value === undefined || value === null || value === '') node.removeAttribute(key);
    else if (node.getAttribute(key) !== String(value)) node.setAttribute(key, String(value));
  };
  function styleElement(node, item) {
    const s = item.style || {};
    const css = node.style;
    css.cssText = '';
    css.color = color(s.color);
    css.backgroundColor = color(s.background);
    css.borderColor = color(s.border_color);
    node.toggleAttribute('data-hover', !!color(s.hover_background));
    node.toggleAttribute('data-down', !!color(s.active_background));
    for (const [key,val] of [['hover',s.hover_background],['down',s.active_background],['focus-color',s.focus_color],['edge',s.border_color]]) {
      if (color(val)) css.setProperty('--'+key,val);
    }
    if (s.font_size) css.setProperty('--font-size',px(s.font_size));
    if (typeof s.opacity === 'number') css.opacity = String(s.opacity);
    if (s.font_weight) css.fontWeight = String(s.font_weight);
    if (s.position === 'absolute') css.position = 'absolute';
    if (s.grow) css.flex = '1 1 0';
    if (s.wrap) css.flexWrap = 'wrap';
    const flex = v => ({start:'flex-start',end:'flex-end',center:'center','space-between':'space-between'})[v] || '';
    css.alignItems = flex(s.align_items);
    css.justifyContent = flex(s.justify_content);
    if (s.overflow === 'scroll') css.overflow = 'auto';
    for (const key of layout) {
      if (s[key] !== undefined) css.setProperty(key.replaceAll('_','-'),px(s[key]));
    }
    if (s.auto_width === false && !s.width && !s.grow) css.width = '100%';
    if (s.flex_direction === 'row' || s.flex_direction === 'column') css.flexDirection = s.flex_direction;
    if (s.gradient && color(s.gradient.from) && color(s.gradient.to)) {
      css.backgroundImage = 'linear-gradient(' + number(s.gradient.angle) + 'deg,' + s.gradient.from + ',' + s.gradient.to + ')';
    }
    if (s.box_shadow) {
      css.boxShadow = children(s.box_shadow).slice(0, 8).map(b =>
        [px(b.x), px(b.y), px(b.blur), px(b.spread), color(b.color,'#000000')].join(' ')).join(',');
    }
    for (const [key,value] of Object.entries(item.web?.style || {})) {
      if (!webStyle.has(key)) throw Error('Unsupported web.style property ' + key);
      let field = text(value);
      if (typeof value === 'number' && !unitless.has(key)) field = px(value);
      if (/[;{}\\]|(?:url|image-set)\s*\(/i.test(field)) throw Error('Invalid web.style value');
      css.setProperty(key.replaceAll('_','-'),field);
    }
  }

  function animate(node, cfg) {
    const signature = cfg ? JSON.stringify([cfg.property,cfg.key,cfg.from,cfg.to,cfg.duration_ms,cfg.delay_ms,cfg.repeat_forever]) : '';
    if (signature !== node._animation) {
      node._effect?.cancel();
      node._effect = null;
      node._animation = signature;
    }
    if (!cfg || reduced.matches || !node.animate) return;
    const frame = v => {
      if (!cfg.property || cfg.property === 'rotation') return {transform:'rotate(' + v + 'deg)'};
      if (cfg.property === 'translate_y') return {transform:'translateY(' + px(v) + ')'};
      return {opacity:Math.min(1,Math.max(0,v))};
    };
    if (!node._effect) {
      node._effect = node.animate([frame(number(cfg.from)),frame(number(cfg.to,360))], {
        duration:Math.max(1,number(cfg.duration_ms,8000)), delay:number(cfg.delay_ms),
        iterations:cfg.repeat_forever === false ? 1 : Infinity, fill:'both',
        easing:cfg.repeat_forever === false ? 'ease-out' : 'linear',
      });
    }
    if (cfg.running === false) node._effect.pause();
    else if (node._effect.playState === 'paused') node._effect.play();
  }

  function draw(parent, items) {
    items.forEach((item, i) => {
      const tag = item.kind === 'Path' ? (item.closed === false ? 'polyline' : 'polygon') :
        ({Group:'g',Circle:'circle',Rect:'rect'})[item.kind];
      if (!tag) throw Error('Unknown Canvas shape ' + item.kind);
      const key = JSON.stringify([tag,item.id,item.animate?.key]);
      let group = parent.children[i];
      if (group?._key !== key) {
        const next = svg('g');
        next._key = key;
        next.append(svg(tag));
        if (group) group.replaceWith(next);
        else parent.append(next);
        group = next;
      }
      attr(group,'transform','translate('+number(item.x)+','+number(item.y)+')');
      const shape = group.firstElementChild;
      if (tag === 'g') draw(shape,children(item));
      else {
        if (tag === 'rect') {
          attr(shape,'width',number(item.width)); attr(shape,'height',number(item.height)); attr(shape,'rx',number(item.radius));
        } else if (tag === 'circle') attr(shape,'r',number(item.radius));
        else attr(shape,'points',children(item.points).map(p=>number(p[1])+','+number(p[2])).join(' '));
        attr(shape,'fill',color(item.fill,'none'));
        attr(shape,'stroke',color(item.stroke,'none'));
        attr(shape,'stroke-width',number(item.stroke_width,1));
        attr(shape,'stroke-linecap','round');
        attr(shape,'stroke-linejoin','round');
      }
      attr(shape,'opacity',number(item.alpha,1));
      animate(shape,item.animate);
    });
    while (parent.children.length > items.length) parent.lastElementChild.remove();
  }

  function tagFor(item) {
    const w = item.web || {};
    if ((item.kind === 'Button' || item.kind === 'Text') && (w.href || w.asset)) return 'a';
    if (item.kind === 'Div' && blocks.has(w.tag)) return w.tag;
    if (item.kind === 'Text' && inline.has(w.tag)) return w.tag;
    if (item.kind === 'Input' && item.multiline) return 'textarea';
    if (!Object.hasOwn(types,item.kind)) throw Error('Unsupported Louvre node ' + item.kind);
    return types[item.kind];
  }
  function track(node) {
    const range = Number(node.max) - Number(node.min);
    node.style.setProperty('--track', (range > 0 ? (node.valueAsNumber - Number(node.min)) / range * 100 : 0) + '%');
  }
  function focus(id, select = false) {
    const node = nodes.get(id);
    if (!node?.isConnected || node.disabled) return;
    node.focus({preventScroll:true});
    if (select) node.select?.();
  }
  function keyChoice(event) {
    const node = event.currentTarget;
    const choices = [...node.parentNode.children].filter(c=>c.dataset.kind==='Tab' && !c.disabled);
    if (choices.length < 2 || event.ctrlKey || event.metaKey || event.altKey) return;
    const i = choices.indexOf(node);
    const next = {ArrowLeft:i-1,ArrowRight:i+1,ArrowUp:i-1,ArrowDown:i+1,Home:0,End:choices.length-1}[event.key];
    if (typeof next === 'number') {
      event.preventDefault();
      const target=choices[(next + choices.length) % choices.length];
      target.focus();
      if (target._item.web?.autoActivate) target.click();
    }
  }
  function create(item, tag) {
    const node = tag === 'svg' ? svg('svg') : el(tag);
    node.dataset.kind = item.kind;
    const fire = (op,value,extra) => send(op,item.id,value,extra);
    if (tag === 'button') {
      node.type = 'button';
      node.onclick = () => { if (!node.disabled) fire('press'); };
      if (item.kind === 'Tab') node.onkeydown = keyChoice;
    } else if (tag === 'a') {
      node.onclick = e => { if (node._item.disabled) e.preventDefault(); };
    } else if (tag === 'dialog') {
      const close = () => nodes.get(node._item.web.close)?.click();
      node.oncancel = e => { e.preventDefault(); close(); };
      node.onclick = e => {
        const r = node.getBoundingClientRect();
        if (e.target === node && (e.clientX < r.x || e.clientX > r.right || e.clientY < r.y || e.clientY > r.bottom)) close();
      };
    } else if (item.kind === 'Slider') {
      node.type = 'range';
      node.step = 'any';
      node.oninput = () => { track(node); node._sent = fire('value',node.valueAsNumber); };
    } else if (item.kind === 'Input') {
      node.autocomplete = 'off';
      node.maxLength = 1024 * 1024;
      node.spellcheck = false;
      node.addEventListener('compositionstart',()=> { node.composing=true; });
      node.addEventListener('compositionend',()=> { node.composing=false; node.oninput(); });
      node.oninput = e => {
        if (node.composing || e?.isComposing || node._last === node.value) return;
        node._last = node.value;
        node._sent = fire('text',node.value);
      };
      node.onkeydown = e => {
        if (e.isComposing || node.composing || e.keyCode === 229) return;
        if (e.key === 'Enter' && (!item.multiline || e.ctrlKey || e.metaKey)) {
          e.preventDefault();
          fire('submit',node.value);
        } else if (e.key === 'Escape' && node._item.web?.search && node.value) {
          e.preventDefault(); e.stopPropagation();
          node.value=''; node.oninput();
        }
      };
    }
    return node;
  }

  function attributes(node, item) {
    const w = item.web || {};
    node._item = item;
    if (item.id) {
      nodes.set(item.id,node);
      attr(node,'data-control',item.id);
      attr(node,'id','lv-'+item.id);
    }
    attr(node,'title',w.title);
    attr(node,'lang',w.lang);
    attr(node,'aria-hidden',w.decorative ? 'true' : null);
    attr(node,'aria-current',w.current);
    attr(node,'aria-live',w.live);
    attr(node,'aria-expanded',w.expanded);
    attr(node,'aria-pressed',w.pressed ?? (item.kind==='Tab' ? !!item.checked : null));
    attr(node,'aria-checked',['Toggle','Checkbox'].includes(item.kind) ? !!item.checked : null);
    attr(node,'aria-keyshortcuts',item.shortcut);
    attr(node,'aria-controls',w.controls ? 'lv-'+w.controls : null);
    attr(node,'tabindex',w.tabIndex);
    attr(node,'role',w.role || ({Toggle:'switch',Checkbox:'checkbox',Table:'grid',VirtualList:'listbox',Canvas:item.label?'img':null})[item.kind] || (w.search?'searchbox':null));
    const fallback = ['Input','Progress','Slider'].includes(item.kind) ? item.placeholder || item.kind : null;
    attr(node,'aria-label',item.label || fallback);
    node.toggleAttribute('hidden',!!w.hidden);
    node.toggleAttribute('data-section',!!w.section);
    node.toggleAttribute('data-sticky',w.style?.position==='sticky');
    if ('disabled' in node) node.disabled = !!item.disabled;
    if (node.localName === 'a') {
      let href;
      if (w.asset) {
        if (!Object.hasOwn(config.downloads,w.asset)) throw Error('Missing [web.files] asset '+w.asset);
        href = config.downloads[w.asset];
      } else if (/^#[^\\]*$/.test(w.href) || /^https?:\/\/[^\s]+$/i.test(w.href)) href=w.href;
      else throw Error('Links require a #fragment or an HTTP(S) URL');
      attr(node,'href',item.disabled ? null : href);
      attr(node,'download',w.download || w.asset);
      attr(node,'target',w.newTab ? '_blank' : null);
      attr(node,'rel',w.newTab ? 'noopener noreferrer' : null);
      attr(node,'aria-disabled',item.disabled);
    }
    styleElement(node,item);
    animate(node,item.animate);
  }

  // Window the visible rows. Bounds, selected index and click keys are read
  // from the same snapshot, never from the previous scroll position.
  function grid(node,item) {
    const list = item.kind === 'VirtualList';
    const columns = children(item.columns);
    const rowHeight = Math.max(12,number(item.rowHeight,38));
    if (list && !columns.length) columns.push({title:''});
    if (!columns.length || !item.source) throw Error(item.kind+' requires ui.rows and columns');
    let rows = pages.get(item.source);
    if (!rows) {
      rows=children(item.source.rows);
      pages.set(item.source,rows);
    }
    let header=node.firstElementChild, body=node.lastElementChild;
    if (!body) {
      header=el('div');body=el('div');
      header.className='lv-grid-header'; body.className='lv-grid-body';
      node.append(header,body);
    }
    const widths=columns.map(c=>number(c.width,150));
    const total=widths.reduce((a,b)=>a+b,0);
    node.style.setProperty('--table-width',list ? '100%' : px(total));
    node.style.setProperty('--table-grid',widths.map((w,i)=> i===widths.length-1?'minmax('+(list?'0':px(w))+',1fr)':px(w)).join(' '));
    node.tabIndex = 0;
    attr(node,'aria-rowcount',list?null:rows.length+1);
    attr(node,'aria-colcount',list?null:columns.length);
    const fill=(row,cells,heading=false)=>{
      columns.forEach((c,i)=>{
        const cell=el('span');
        if (!list) attr(cell,'role',heading?'columnheader':'gridcell');
        if (c.tabular) cell.style.fontVariantNumeric='tabular-nums';
        cell.textContent=text(cells[i]);
        row.append(cell);
      });
    };
    header.replaceChildren();
    header.style.display=list?'none':'grid';
    header.setAttribute('role','row');
    if (!list) fill(header,columns.map(c=>c.title),true);
    body.style.height=px(rows.length*rowHeight);
    let first=-1, end=0;
    function renderRows(){
      if (!rows.length) { body.textContent=item.empty || '';return; }
      const from=Math.max(0,Math.floor(node.scrollTop/rowHeight)-4);
      const to=Math.min(rows.length,from+Math.ceil((node.clientHeight||item.style.height)/rowHeight)+9);
      if (first===from && end===to) return;
      first=from;end=to;
      body.replaceChildren();
      for (let i=from;i<to;i++) {
        const row=el('div');
        row.className='lv-grid-row';
        row.style.top=px(i*rowHeight);
        row.style.height=px(rowHeight);
        row.setAttribute('role',list?'option':'row');
        attr(row,'aria-rowindex',list?null:i+2);
        attr(row,'aria-selected',item.selected===i+1);
        row.onclick=()=>{if(!item.disabled) send('row',item.id,i+1,rows[i].key);};
        fill(row,children(rows[i].cells));
        body.append(row);
      }
    }
    node.onkeydown=e=>{
      if (item.disabled || !rows.length || !['ArrowUp','ArrowDown','Home','End','Enter'].includes(e.key)) return;
      const selected=number(item.selected);
      const index=Math.max(1,Math.min(rows.length,({ArrowUp:selected-1,ArrowDown:selected+1,Home:1,End:rows.length,Enter:selected||1})[e.key]));
      e.preventDefault();
      if ((index-1)*rowHeight<node.scrollTop) node.scrollTop=(index-1)*rowHeight;
      if (index*rowHeight>node.scrollTop+node.clientHeight-(list?0:36)) node.scrollTop=index*rowHeight-node.clientHeight+(list?0:36);
      send('row',item.id,index,rows[index-1].key);
    };
    node.onscroll=renderRows;
    if (!node._observer) {
      node._observer=new ResizeObserver(()=>node.onscroll?.());
      node._observer.observe(node);
    }
    renderRows();
  }

  function cleanup(node) {
    if (node.localName === 'dialog' && node.open) node.close();
    if (node._observer) node._observer.disconnect();
    if (node.dataset?.control && nodes.get(node.dataset.control) === node) nodes.delete(node.dataset.control);
    for (const child of node.children) cleanup(child);
  }
  function group(node, item) {
    const w = item.web || {};
    const field = node.querySelector(':scope > input, :scope > textarea');
    const grouped = w.focusWithin ?? (field && field._item?.style?.border_width===0 && item.style.border_width>0);
    node.toggleAttribute('data-focus-group',!!grouped);
    if (!grouped && !w.popup) {
      node.onclick = node.onmousedown = node.onkeydown = null;
      return;
    }
    const center = () => w.focusTarget ? nodes.get(w.focusTarget) : field;
    const trigger = node.firstElementChild;
    const options = () => [...node.querySelectorAll('[data-kind=Tab]:enabled')];
    if (w.popup && trigger) {
      const list = options();
      trigger.setAttribute('aria-expanded',String(!!list.length));
      if (list.length && node._requestOption) {
        (list.find(c=>c.getAttribute('aria-pressed')==='true') || list[node._requestOption==='last'?list.length-1:0]).focus();
        node._requestOption = null;
      }
    }
    node.onmousedown = e => {
      if (grouped && e.target.closest('button')) e.preventDefault();
    };
    node.onclick = e => {
      if (grouped && e.target!==center()) center()?.focus({preventScroll:true});
      if (w.popup && e.target.dataset.kind==='Tab') trigger?.focus({preventScroll:true});
    };
    node.onkeydown = e => {
      if (!w.popup || !trigger) return;
      const list = options();
      if (e.key==='Escape' && list.length) {
        e.preventDefault();e.stopPropagation();trigger.click();trigger.focus();
      } else if (e.target===trigger && ['ArrowDown','ArrowUp'].includes(e.key)) {
        e.preventDefault();
        const last = e.key==='ArrowUp';
        if (list.length) list[last ? list.length-1 : 0].focus();
        else {node._requestOption=last?'last':'first';trigger.click();}
      }
    };
  }
  function patch(parent, index, item, seq) {
    if (item===null) return;
    const tag = tagFor(item);
    const key = JSON.stringify([item.id,item.kind,tag]);
    let node = parent.children[index];
    const fresh = node?._key !== key;
    if (fresh) {
      const child = create(item,tag);
      child._key = key;
      if (node) {cleanup(node);node.replaceWith(child);}
      else parent.append(child);
      node=child;
    }
    const w = item.web || {};
    if (item.source===null && !fresh) item.source=node._item.source;
    attributes(node,item);
    switch (item.kind) {
      case 'Input':
        node.placeholder=text(item.placeholder);
        node.enterKeyHint=w.search?'search':item.multiline?'enter':'done';
        if (!node.composing && (node._sent||0)<=seq) {
          const value=text(item.value,text(item.text));
          if (node.value!==value) node.value=value;
          node._last=value;
        }
        break;
      case 'Image': {
        if (!Object.hasOwn(config.images,item.src)) throw Error('Missing image in package.assets: '+text(item.src));
        node.alt=text(item.label);
        node.loading=w.loading==='lazy'?'lazy':'eager';
        attr(node,'src',config.images[item.src]);
        break;
      }
      case 'Slider':
        node.min=number(item.min);
        node.max=number(item.max,100);
        if ((node._sent||0)<=seq) node.value=number(item.value);
        track(node);
        break;
      case 'Progress':
        node.max=Math.max(0.001,number(item.max,100)-number(item.min));
        node.value=number(item.value)-number(item.min);
        break;
      case 'Canvas':
        attr(node,'viewBox','0 0 '+number(item.style.width,300)+' '+number(item.style.height,150));
        draw(node,children(item));
        break;
      case 'Table':
      case 'VirtualList': grid(node,item);break;
      default: {
        const value=text(item.text);
        if (node.firstChild?.nodeType===3) {
          if (!value) node.firstChild.remove();
          else if (node.firstChild.data!==value) node.firstChild.data=value;
        } else if (value) node.prepend(document.createTextNode(value));
        const list=children(item);
        if (actions.has(item.kind)) node.classList.toggle('default-mark',!list.length);
        const focused=w.returnFocus && node.contains(document.activeElement) ? document.activeElement : null;
        list.forEach((child,i)=>patch(node,i,child,seq));
        while (node.children.length>list.length) {
          cleanup(node.lastElementChild);
          node.lastElementChild.remove();
        }
        if (focused && !focused.isConnected) focus(w.returnFocus);
        if (item.kind==='Div') group(node,item);
        if (tag==='dialog' && !node.open) {
          node.showModal();
          if (w.initialFocus) focus(w.initialFocus);
        }
      }
    }
    if (fresh && item.autofocus) queueMicrotask(()=>{
      if (node.isConnected && node.getClientRects().length) node.focus({preventScroll:true});
    });
  }

  // Keyboard navigation may focus a control covered by a sticky toolbar.
  document.addEventListener('focusin', e => {
    const node=e.target;
    if (!node.matches(':focus-visible') || node.closest('dialog')) return;
    const box=node.getBoundingClientRect();
    const x=Math.max(0,Math.min(innerWidth-1,box.left+box.width/2));
    let edge=0;
    for (let level=0;level<8;level++) {
      const overlay=document.elementFromPoint(x,edge+1)?.closest('[data-sticky]');
      if (!overlay || overlay.contains(node)) break;
      const bottom=overlay.getBoundingClientRect().bottom;
      if (bottom<=edge || bottom>=innerHeight*.75) break;
      edge=bottom;
    }
    if (edge && box.top<edge+4 && box.bottom>0) window.scrollBy({top:box.top-edge-6,behavior:'instant'});
  });
  document.addEventListener('keydown', e => {
    if (e.defaultPrevented || e.isComposing || e.keyCode===229 || e.target.composing) return;
    if (e.key==='Escape') {
      let control=e.target;
      while (control && !control._item?.web?.escape) control=control.parentElement;
      const escape=nodes.get(control?._item?.web?.escape);
      if (escape && !escape.disabled) {e.preventDefault();escape.click();return;}
    }
    const editable = e.target.matches('input,textarea,[contenteditable=true]');
    if (editable && !e.ctrlKey && !e.metaKey && !e.altKey) return;
    const dialog = root.querySelector('dialog[open]');
    for (const node of nodes.values()) {
      const shortcut = node._item.shortcut;
      if (!shortcut || node.disabled || (dialog && !dialog.contains(node)) || !node.getClientRects().length) continue;
      const parts=shortcut.toLowerCase().replaceAll('+','-').split('-');
      const key=parts.pop();
      if (key!==e.key.toLowerCase() || parts.includes('shift')!==e.shiftKey || parts.includes('alt')!==e.altKey) continue;
      if (parts.includes('mod')) { if (!e.metaKey && !e.ctrlKey) continue; }
      else if ((parts.includes('cmd')||parts.includes('meta'))!==e.metaKey || parts.includes('ctrl')!==e.ctrlKey) continue;
      e.preventDefault();
      if (node.dataset.kind==='Input') {node.scrollIntoView({block:'center'});node.focus();node.select();}
      else node.click();
      return;
    }
  });
  return {
    focus, nodes,
    paint(frame,seq) {
      const theme=frame.info.theme;
      for (const [key,value] of Object.entries(theme)) {
        if (color(value)) document.documentElement.style.setProperty('--'+key,value);
      }
      document.documentElement.style.colorScheme=theme.mode;
      document.documentElement.dataset.mode=theme.mode;
      if (frame.info.title && document.title!==frame.info.title) document.title=frame.info.title;
      patch(root,0,frame.root,seq);
    },
  };
}
