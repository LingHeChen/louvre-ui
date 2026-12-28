// Dedicated classic worker. Only the prepackaged sources ever reach loadstring.
let vm, step, start, timer;
let queue = Promise.resolve();

async function boot({width, height, scale, theme, base, hash, locale, insets}) {
  vm = await LuauState.createAsync();
  const compile = (code, path) => vm.loadstring(code, '@' + path, true);
  const [register, init] = await compile(program.host, 'louvre/web.luau')();
  for (const [name, source] of program.core) {
    await register('core', name, compile(source, name + '.luau'));
  }
  for (const [kind, map] of [['env', program.env], ['app', program.app]]) {
    for (const [key, value] of Object.entries(map)) await register(kind, key, value);
  }
  for (const [scope, deps] of Object.entries(program.imports)) {
    for (const [name, path] of Object.entries(deps)) await register('import', scope, name, path);
  }
  for (const [prefix, map] of [['@sdk/', program.sdk], ['', program.files]]) {
    for (const [path, source] of Object.entries(map)) {
      await register('source', prefix + path, compile(source, prefix + path));
    }
  }
  await register('licenses', '', program.licenses);
  await register('dev', '', program.dev);
  [step] = await init(program.entry, width, height, scale, theme, base, hash, locale, ...insets);
  start = performance.now();
}

let last = 0;
async function receive(message) {
  const {op, id, value, extra, detail, seq} = message;
  clearTimeout(timer);
  if (op === 'init') await boot(message);
  if (op === 'dispose') {
    if (step) await step(performance.now() - start, op);
    vm?.destroy();
    close();
    return;
  }
  if (seq) last = seq;
  if (op === 'tick') postMessage({running:true});
  const [json, delay] = await step(performance.now() - start, op, id, value, extra, detail, ...(message.insets || []));
  postMessage({frame:JSON.parse(json), seq:last});
  if (delay >= 0) timer = setTimeout(() => enqueue({op:'tick'}), Math.max(1, Math.ceil(delay)));
}

function enqueue(message) {
  queue = queue.then(() => receive(message)).catch(error => {
    postMessage({error:String(error?.message ?? error).slice(0, 2048)});
    close();
  });
}
self.onmessage = event => enqueue(event.data);
