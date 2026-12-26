'use strict';

const $ = (selector, el = document) => el.querySelector(selector);
const all = (selector, el = document) => Array.from(el.querySelectorAll(selector));
const root = document.documentElement;
const base = new URL(root.dataset.root, location.href);
const asset = path => new URL(path, base).href;
const urlFor = page => asset(page.path ? page.path + '/' : './');
const rawFor = page => asset((page.path || 'index') + '.md');
const theme = $('#theme');

function setTheme(dark) {
  root.dataset.theme = dark ? 'dark' : 'light';
  theme.setAttribute('aria-pressed', String(dark));
  $('meta[name="theme-color"]').content = dark ? '#10131c' : '#fbfbf8';
}
setTheme(root.dataset.theme === 'dark');
theme.hidden = false;
theme.onclick = () => {
  setTheme(root.dataset.theme !== 'dark');
  try { localStorage.setItem('louvre-theme', root.dataset.theme); } catch { /* Session only. */ }
};

const menu = $('[data-menu]');
const panel = $('#menu-panel');
const narrow = matchMedia('(max-width:930px)');
const sidebar = $('#contents');
function revealActive() {
  const active = $('[aria-current]', sidebar);
  if (!active) return;
  const top = active.getBoundingClientRect().top - sidebar.getBoundingClientRect().top;
  if (top < 0 || top > sidebar.clientHeight - 64) sidebar.scrollTop += top - sidebar.clientHeight * 0.35;
}
function placeNav() {
  if (panel.open) panel.close();
  if (narrow.matches) panel.append(sidebar);
  else $('.shell').prepend(sidebar);
  menu.hidden = !narrow.matches;
  if (!narrow.matches) revealActive();
}
menu.onclick = () => {
  panel.showModal();
  menu.setAttribute('aria-expanded', 'true');
  revealActive();
};
panel.addEventListener('close', () => menu.setAttribute('aria-expanded', 'false'));
narrow.addEventListener('change', placeNav);
placeNav();
all('[data-close]').forEach(button => button.onclick = () => button.closest('dialog').close());
all('dialog').forEach(dialog => dialog.addEventListener('click', event => {
  if (event.target !== dialog) return;
  const r = dialog.getBoundingClientRect();
  if (event.clientX < r.left || event.clientX > r.right || event.clientY < r.top || event.clientY > r.bottom) dialog.close();
}));
const toc = all('.toc a').map(link => ({link, title: document.getElementById(decodeURIComponent(link.hash.slice(1)))}));
if (toc.length) {
  let previous;
  function observeHeadings() {
    const start = $('.top').offsetHeight + 50;
    const atEnd = window.scrollY + innerHeight >= root.scrollHeight - 4;
    let current = toc[0];
    for (const item of toc) {
      if (atEnd || item.title.getBoundingClientRect().top <= start) current = item;
    }
    if (previous === current) return;
    previous?.link.removeAttribute('aria-current');
    current.link.setAttribute('aria-current', 'location');
    previous = current;
  }
  observeHeadings();
  addEventListener('scroll', observeHeadings, {passive:true});
}

const notice = $('#toast');
let toastTimer;
function toast(message) {
  notice.textContent = message;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { notice.textContent = ''; }, 2700);
}
async function readText(href) {
  const response = await fetch(href);
  if (!response.ok) throw new Error('读取文档失败');
  return response.text();
}
async function copy(textPromise, success) {
  // Safari requires initiating clipboard access while the click is still active.
  const value = Promise.resolve(textPromise);
  try {
    if (navigator.clipboard?.write && window.ClipboardItem) {
      const text = value.then(content => new Blob([content], {type: 'text/plain'}));
      await navigator.clipboard.write([new ClipboardItem({'text/plain': text})]);
    } else {
      await navigator.clipboard.writeText(await value);
    }
    toast(success);
  } catch {
    const dialog = $('#clipboard');
    try {
      const area = $('textarea', dialog);
      area.value = await value;
      dialog.showModal();
      area.select();
    } catch {
      toast('未能读取文档，请检查连接后重试。');
    }
  }
}
all('[data-copy]').forEach(button => {
  button.hidden = false;
  button.onclick = () => {
    const kind = button.dataset.copy;
    if (kind === 'code') copy($('code', button.closest('.snippet')).textContent, '已复制代码');
    if (kind === 'page') copy(readText(rawFor({path: root.dataset.page})), '已复制本页 Markdown，可粘贴给 AI');
    if (kind === 'start') copy(readText(asset('../llms-quickstart.txt')), '已复制上手文档，可直接粘贴给 AI');
    if (kind === 'prompt') copy($('#prompt').content.textContent, '已复制提示词，可粘贴给 AI');
  };
});

const clean = s => s.toLowerCase().trim().replace(/\s+/g, ' ');
let catalog;
function index() {
  if (!catalog) {
    catalog = readText(asset('search.json?v=' + root.dataset.cache)).then(JSON.parse)
      .catch(error => { catalog = null; throw error; });
  }
  return catalog;
}

const search = $('#search');
const input = $('input', search);
const results = $('#results');
const searchStatus = $('#search-status');
const openSearch = $('#open-search');
let entries = [];
let focusIndex = 0;

function scorePage(p, query) {
  const title = clean(p.title);
  const name = title.split(' ')[0];
  const module = p.path.split('/')[1] || '';
  const field = clean(p.keywords);
  const summary = clean(p.summary);
  const exact = query === name || title.split(' ').includes(query) || query === module;
  if (p.path.startsWith('components/') && query === 'ui.' + name) return 120;
  if (p.path.startsWith('modules/') && (query === name || (module === 'globals' && query === 'await'))) return 112;
  if (exact) return 100;
  if (p.path.startsWith('reference/') && field.split(' ').includes(query)) return 98;
  if (p.path.startsWith('modules/') && query.startsWith(module + '.') && p.terms.includes(query.split('.')[1])) return 97;
  if (field.split(' ').includes(query)) return 94;
  if (title.includes(query)) return 90;
  if (p.headings.some(h => clean(h.title).includes(query))) return 65;
  if (summary.includes(query)) return 55;
  const tokens = query.split(/[\s.:/]+/).filter(Boolean);
  const searchable = [field, title, summary, p.path, p.section, p.terms].join(' ');
  if (!tokens.length || !tokens.every(token => searchable.includes(token))) return 0;
  return 15 + tokens.filter(t => title.includes(t)).length * 8 + Number(p.terms.includes(query)) * 5;
}

function highlightItem(next, scroll = true) {
  const links = all('[role=option]', results);
  if (!links.length) return;
  focusIndex = (next + links.length) % links.length;
  links.forEach((link, i) => link.setAttribute('aria-selected', String(i === focusIndex)));
  input.setAttribute('aria-activedescendant', links[focusIndex].id);
  if (scroll) links[focusIndex].scrollIntoView({block:'nearest'});
}

function updateResults() {
  const query = clean(input.value);
  const defaults = ['guides/first-window', 'components', 'components/button', 'modules/http', 'reference/cli', 'ai'];
  const pages = query
    ? entries.map(p => [p, scorePage(p, query)]).filter(pair => pair[1]).sort((a, b) => b[1] - a[1]).map(pair => pair[0])
    : defaults.map(path => entries.find(p => p.path === path));
  results.replaceChildren();
  input.removeAttribute('aria-activedescendant');
  searchStatus.textContent = !query ? '常用文档' : pages.length ? pages.length + ' 个结果' : '未找到匹配页面，试试 Button、表单或打包';
  pages.forEach((p, i) => {
    const a = document.createElement('a');
    a.href = urlFor(p);
    a.id = 'item-' + i;
    a.role = 'option';
    a.tabIndex = -1;
    const title = document.createElement('strong');
    title.textContent = p.title;
    const info = document.createElement('small');
    info.textContent = (p.section ? p.section + ' · ' : '') + p.summary;
    a.append(title, info);
    a.onpointermove = () => { if (focusIndex !== i) highlightItem(i, false); };
    a.onclick = () => search.close();
    results.append(a);
  });
  results.scrollTop = 0;
  highlightItem(0, false);
}

async function startSearch() {
  if (search.open || $('dialog[open]')) return;
  search.showModal();
  input.value = '';
  input.focus();
  results.replaceChildren();
  searchStatus.textContent = '正在载入索引…';
  try {
    entries = await index();
    updateResults();
  } catch {
    searchStatus.textContent = '无法读取索引，请稍后重试或使用文档目录。';
  }
}

openSearch.hidden = false;
openSearch.onclick = startSearch;
if (!/Mac|iPhone|iPad/.test(navigator.platform)) $('kbd', openSearch).textContent = 'Ctrl K';
input.oninput = () => { if (entries.length) updateResults(); };
input.onkeydown = event => {
  if (event.isComposing) return;
  if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
    event.preventDefault();
    highlightItem(focusIndex + (event.key === 'ArrowDown' ? 1 : -1));
  } else if (event.key === 'Enter') {
    event.preventDefault();
    all('a', results)[focusIndex]?.click();
  } else if (event.key === 'Escape') {
    event.preventDefault();
    search.close();
  }
};
addEventListener('keydown', event => {
  if (event.isComposing || $('dialog[open]')) return;
  const shortcut = (event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k';
  const slash = event.key === '/' && !event.target.closest('input,textarea,[contenteditable]');
  if (shortcut || slash) {
    event.preventDefault();
    startSearch();
  }
});

const filters = $('.filters');
if (filters) {
  filters.hidden = false;
  const field = $('input', filters);
  const categories = all('button', filters);
  function filterList() {
    const query = clean(field.value).replace(/^ui\./, '');
    const active = $('[aria-pressed=true]', filters);
    let found = 0;
    all('[data-group]').forEach(section => {
      const available = active === categories[0] || active.textContent === section.dataset.group;
      let any = false;
      all('.entry,.component-card', section).forEach(card => {
        card.hidden = !available || !clean(card.textContent + ' ' + section.dataset.group).includes(query);
        if (!card.hidden) { any = true; found++; }
      });
      section.hidden = !any;
    });
    $('.empty').hidden = found > 0;
  }
  categories.forEach(button => button.onclick = () => {
    categories.forEach(b => b.setAttribute('aria-pressed', String(b === button)));
    filterList();
  });
  field.oninput = filterList;
  filterList();
}

async function picker(el) {
  const docs = (await index()).filter(p => p.path.includes('/'));
  const options = $('.options', el);
  const selected = new Set();
  const paths = new Map(docs.map(p => [p.path, p]));
  const separator = '\n---\n\n';
  const chosen = $('.picked', el);
  const templates = all('[data-recipe]', el);
  const task = $('.task-example', el);
  const share = $('#share-docs');
  const initial = new URLSearchParams(location.search).get('read');
  function choose(list) {
    selected.clear();
    for (const path of list.split(',')) if (paths.has(path)) selected.add(paths.get(path));
  }
  if (initial) choose(initial);
  const find = $('.picker-search input', el);
  const collect = $('#collect');
  const save = $('#save');
  const clear = $('#clear');
  const status = $('#selection');
  const checks = [];
  function refresh() {
    const query = clean(find.value).replace(/^ui\./, '');
    let visible = 0;
    for (const item of checks) {
      item.label.hidden = !item.key.includes(query);
      item.box.checked = selected.has(item.page);
      if (!item.label.hidden) visible++;
    }
    const pages = Array.from(selected);
    const list = pages.map(p => p.path).join(',');
    const size = pages.reduce((n, p) => n + p.bytes, Math.max(0, pages.length - 1) * separator.length);
    status.textContent = (visible ? '' : '没有匹配页面 · ') + '已选 ' + pages.length + ' 篇' +
      (size ? ' · ' + size.toLocaleString('en-US') + ' 字节' : '');
    save.disabled = collect.disabled = clear.disabled = share.disabled = !pages.length;
    task.hidden = true;
    for (const button of templates) {
      const active = button.dataset.docs === list;
      button.setAttribute('aria-pressed', String(active));
      if (active) {
        task.hidden = false;
        $('span', task).textContent = button.title;
        $('#copy-task').onclick = () => {
          const publicURL = new URL('tasks/' + button.dataset.recipe + '.txt', $('link[rel=canonical]').href);
          const prompt = $('#prompt').content.textContent + button.title +
            '\n本任务的示例与接口资料见 ' + publicURL.href;
          copy(prompt, '已复制任务提示词，可直接粘贴给 AI');
        };
      }
    }
    chosen.hidden = !pages.length;
    chosen.replaceChildren(...pages.map((page, i) => {
      const button = document.createElement('button');
      button.type = 'button';
      button.textContent = page.title + ' ×';
      button.setAttribute('aria-label', '移除 ' + page.title);
      button.onclick = () => {
        selected.delete(page);
        refresh();
        (chosen.children[i] || chosen.lastElementChild || find).focus();
      };
      return button;
    }));
  }
  for (const page of docs) {
    const label = document.createElement('label');
    const box = document.createElement('input');
    box.type = 'checkbox';
    box.value = page.path;
    box.onchange = () => {
      if (box.checked) selected.add(page);
      else selected.delete(page);
      refresh();
    };
    checks.push({page, label, box, key:clean([page.title, page.keywords, page.section, page.path].join(' '))});
    label.append(box, document.createTextNode(page.title));
    options.append(label);
  }
  for (const button of templates) button.onclick = () => {
    choose(button.dataset.docs);
    find.value = '';
    refresh();
  };
  share.onclick = () => {
    const link = new URL(asset('ai/'));
    link.searchParams.set('read', Array.from(selected, page => page.path).join(','));
    link.hash = 'picker';
    copy(link.href, '已复制所选文档的链接');
  };
  find.oninput = refresh;
  clear.onclick = () => { selected.clear(); find.value = ''; refresh(); };
  async function combine() {
    const pages = Array.from(selected);
    const parts = await Promise.all(pages.map(p => readText(rawFor(p))));
    return parts.join(separator);
  }
  collect.onclick = () => copy(combine(), '已复制 ' + selected.size + ' 篇 Markdown 文档');
  save.onclick = async () => {
    try {
      const data = new Blob([await combine()], {type:'text/markdown;charset=utf-8'});
      const link = document.createElement('a');
      link.href = URL.createObjectURL(data);
      link.download = 'louvre-ui-docs.md';
      document.body.append(link);
      link.click();
      link.remove();
      setTimeout(() => URL.revokeObjectURL(link.href), 30000);
    } catch { toast('未能读取文档，请检查连接后重试。'); }
  };
  refresh();
  el.hidden = false;
  if (location.hash === '#picker') el.scrollIntoView({block:'start'});
}
if ($('#picker')) picker($('#picker')).catch(() => toast('组合工具暂时不可用，仍可查阅下方纯文本文档。'));

const labModule = name => asset('lab/' + name + '.js?v=' + root.dataset.cache);
if ($('.web-demo')) {
  import(labModule('session')).then(({attachPreview}) => attachPreview($('.preview')))
    .catch(() => toast('网页预览未能加载，原生截图和源代码仍可用。'));
}
if ($('.lab')) {
  import(labModule('editor')).then(({attachEditor}) => attachEditor($('.lab'), {copy, toast, asset}))
    .catch(() => toast('试写模块未能加载，刷新重试或下载源代码。'));
}
