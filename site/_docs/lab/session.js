import { render } from './render.js';

export function session(box) {
  const status = box.querySelector('.sim-status');
  const area = box.querySelector('.sim-area');
  const shell = box.querySelector('.sim-window');
  const warning = box.querySelector('.sim-warning');
  const stage = box.querySelector('.sim-view');
  let worker;
  let previousSample = false;
  let generation = 0;
  let watchdog;
  let inflight = 0;
  let pending = null;
  let lastSource = '';
  let lastFile = 'main.luau';

  function resize() {
    if (!shell.offsetWidth || !stage.clientWidth) return;
    const scale = Math.min(1, stage.clientWidth / shell.offsetWidth);
    shell.style.transform = 'scale(' + scale + ')';
    area.style.width = Math.ceil(shell.offsetWidth * scale) + 'px';
    area.style.height = Math.ceil(shell.offsetHeight * scale) + 'px';
  }
  let nextResize = 0;
  // Scaling the window can change the stage height. Defer writes to the next frame.
  const observer = new ResizeObserver(() => {
    if (!nextResize) nextResize = requestAnimationFrame(() => {
      nextResize = 0;
      resize();
    });
  });
  observer.observe(stage);
  observer.observe(shell);
  function stop() {
    worker?.terminate();
    worker = null;
    clearTimeout(watchdog);
    inflight = 0;
    pending = null;
  }
  function fail(message) {
    stop();
    status.textContent = '已停止';
    box.dataset.state = 'error';
    warning.textContent = message;
    warning.hidden = false;
    area.hidden = true;
    box.querySelector('.sim-log').hidden = true;
  }
  function limit(ms, message) {
    clearTimeout(watchdog);
    watchdog = setTimeout(() => fail(message), ms);
  }
  function send(event, id, value) {
    if (!worker) return;
    // Coalesce rapid input, but never drop a subsequent submit or button event.
    if (inflight && (event === 'text' || event === 'value')) {
      if (!pending || pending.id === id) {
        pending = {event, id, value, generation};
        return;
      }
    }
    if (pending) {
      worker.postMessage(pending);
      inflight++;
      pending = null;
    }
    if (++inflight > 48) return fail('操作过快，请重新运行。');
    worker.postMessage({event, id, value, generation});
  }
  function run(source, bundled = false, filename = 'main.luau') {
    // Bundled examples may share the WASM loader, never a Luau state.
    // Edited and shared code always gets its own worker.
    if (new TextEncoder().encode(source).length > 32768) {
      fail('在线试写仅支持 32 KiB 以内的单文件');
      return;
    }
    const reuse = worker && previousSample && bundled && !inflight && box.dataset.state === 'running';
    if (!reuse) stop();
    previousSample = bundled;
    generation++;
    lastSource = source;
    lastFile = filename;
    box.dataset.state = 'loading';
    status.textContent = '正在加载 Luau…';
    area.hidden = true;
    warning.hidden = true;
    box.querySelector('.sim-log').hidden = true;
    box.querySelector('.sim-body').replaceChildren();
    try {
      const url = new URL('./worker.js', import.meta.url);
      url.search = new URL(import.meta.url).search;
      const agent = worker || new Worker(url, {type:'module', name:'Louvre UI · Luau'});
      worker = agent;
      const init = () => agent.postMessage({event:'init', generation, source, filename});
      limit(18000, 'Luau 引擎加载超时，请检查网络并重试。');
      agent.onerror = () => {
        if (worker === agent) fail('无法加载 Luau 引擎。请使用支持 WebAssembly 的现代浏览器，或下载脚本在桌面运行。');
      };
      agent.onmessage = ({data}) => {
        if (worker !== agent) return;
        if (data.status === 'booted') {
          init();
          return;
        }
        if (data.generation !== generation) return;
        if (data.status === 'working') {
          limit(1800, '本次执行超过时间限制。检查循环和递归后，点击运行。');
          return;
        }
        clearTimeout(watchdog);
        if (data.status === 'failed') return fail(data.error);
        if (data.status !== 'ready') return;
        if (inflight && data.event !== 'tick') inflight--;
        if (pending) {
          const update = pending;
          pending = null;
          send(update.event, update.id, update.value);
          return;
        }
        if (inflight) return;
        try {
          render(box, data.frame, send);
          status.textContent = '运行中';
          box.dataset.state = 'running';
          area.hidden = false;
          resize();
        } catch (error) {
          fail(error.message);
        }
      };
      if (reuse) init();
    } catch {
      fail('当前浏览器无法创建预览环境，请在桌面运行。');
    }
  }
  function review(message) {
    stop();
    box.dataset.state = 'review';
    status.textContent = '等待手动运行';
    box.querySelector('.sim-log').hidden = true;
    box.querySelector('.sim-body').replaceChildren();
    warning.textContent = message;
    warning.hidden = false;
    area.hidden = true;
  }
  addEventListener('pagehide', stop);
  addEventListener('pageshow', e => {
    if (e.persisted && lastSource && !box.closest('[hidden]') && box.dataset.state === 'running') run(lastSource, previousSample, lastFile);
  });
  return {run, stop, review, fail};
}

export function attachPreview(container) {
  const box = container.querySelector('.sim');
  const view = session(box);
  const source = document.querySelector('article code.language-luau').textContent;
  const buttons = container.querySelectorAll('[data-preview]');
  for (const button of buttons) {
    button.disabled = button.hidden = false;
    button.onclick = () => {
      const web = button.dataset.preview === 'web';
      for (const tab of buttons) tab.setAttribute('aria-pressed', String(tab === button));
      container.querySelector('.stage>img').hidden = web;
      container.querySelector('.web-demo').hidden = !web;
      if (web) view.run(source);
      else view.stop();
    };
  }
}
