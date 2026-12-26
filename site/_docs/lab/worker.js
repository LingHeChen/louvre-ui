// Each run owns a short-lived Luau VM. No DOM objects or JS functions enter application globals.
import { LuauState } from './engine/index.js';

let vm;
let active = 0;
let runtime;
let dispatch;
let start;
let timer;
let queue = Promise.resolve();

async function accept(message) {
  const {event, id, value, generation} = message;
  if (event !== 'init' && generation !== active) return;
  clearTimeout(timer);
  try {
    if (event === 'init') {
      active = generation;
      if (typeof message.source !== 'string' || new TextEncoder().encode(message.source).length > 32768) {
        throw new Error('在线试写仅支持 32 KiB 以内的单文件');
      }
      dispatch = null;
      vm?.destroy();
      if (!runtime) {
        const url = new URL('runtime.txt', import.meta.url);
        url.search = new URL(import.meta.url).search;
        const files = await fetch(url);
        if (!files.ok) throw new Error('框架加载失败，请重试');
        runtime = await files.text();
      }
      vm = await LuauState.createAsync();
      postMessage({status:'working', generation});
      // Compile as separate chunks. User code never executes in the internal loader's environment.
      const bootstrap = vm.loadstring(runtime, '@louvre.luau', true);
      const entry = vm.loadstring(message.source, '@' + message.filename, true);
      [dispatch] = await bootstrap(entry);
      start = performance.now();
    } else {
      postMessage({status:'working', generation});
    }
    const [json, delay] = await dispatch(performance.now() - start, event, id, value);
    postMessage({status:'ready', generation, event, frame:JSON.parse(json)});
    if (delay >= 0) timer = setTimeout(() => enqueue({event:'tick', generation}), Math.max(16, Math.ceil(delay)));
  } catch (e) {
    postMessage({status:'failed', generation, error:String(e?.message ?? e).slice(0, 900)});
    close();
  }
}
function enqueue(message) {
  queue = queue.then(() => accept(message));
}
onmessage = event => enqueue(event.data);
// Module initialization may await the browser-specific WASM loader.
postMessage({status:'booted'});
