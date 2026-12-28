'use strict';

const $ = selector => document.querySelector(selector);
const $$ = selector => document.querySelectorAll(selector);
const root = document.documentElement;
root.classList.add('js');

// Keep language in shareable URLs. The original document remains usable without JS.
const language = $('#language');
const originalTitle = document.title;
let english = new URL(location.href).searchParams.get('lang') === 'en';
const labels = [...$$('[data-en], [data-label]')].map(node => {
  const aria = node.hasAttribute('data-label');
  return {node, aria, zh: aria ? node.ariaLabel : node.textContent, en: aria ? node.dataset.label : node.dataset.en};
});

function translate() {
  root.lang = english ? 'en' : 'zh-CN';
  document.title = english ? 'Louvre UI · Luau apps for desktop and web' : originalTitle;
  for (const {node, aria, zh, en} of labels) {
    const content = english ? en : zh;
    if (aria) node.ariaLabel = content;
    else node.textContent = content;
  }
  language.lang = english ? 'zh-CN' : 'en';
  language.ariaLabel = english ? '中文 · 切换为中文' : 'EN · Switch to English';
  language.querySelector('span').textContent = english ? '中' : 'EN';
}
language.onclick = () => {
  english = !english;
  translate();
  const url = new URL(location.href);
  if (english) url.searchParams.set('lang', 'en');
  else url.searchParams.delete('lang');
  history.replaceState(null, '', url);
};
translate();
language.hidden = false;

const theme = $('#theme');
function setTheme(dark) {
  root.dataset.theme = dark ? 'dark' : 'light';
  theme.setAttribute('aria-pressed', dark);
  $('meta[name="theme-color"]').content = dark ? '#10131c' : '#fbfbf8';
}
try {
  setTheme(localStorage.getItem('louvre-theme') === 'dark');
} catch { setTheme(false); }
theme.onclick = () => {
  setTheme(root.dataset.theme !== 'dark');
  try { localStorage.setItem('louvre-theme', root.dataset.theme); } catch { /* Session only. */ }
};
theme.hidden = false;

const menu = $('#menu');
const nav = $('#nav');
function showMenu(open) {
  menu.setAttribute('aria-expanded', open);
  nav.classList.toggle('open', open);
}
menu.hidden = false;
menu.onclick = event => {
  const opening = !nav.classList.contains('open');
  showMenu(opening);
  if (opening && event.detail === 0) nav.querySelector('a').focus();
};
document.addEventListener('click', event => {
  if (!menu.contains(event.target)) showMenu(false);
});
document.addEventListener('focusin', event => {
  if (event.target !== menu && !nav.contains(event.target)) showMenu(false);
});
document.addEventListener('keydown', event => {
  if (event.key === 'Escape' && nav.classList.contains('open')) {
    showMenu(false);
    menu.focus();
  }
});
matchMedia('(max-width: 760px)').addEventListener('change', () => showMenu(false));

const downloads = $('#downloads');
if (downloads.showModal) {
  for (const link of $$('[data-download]')) {
    link.setAttribute('aria-haspopup', 'dialog');
    link.onclick = event => {
      if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
      event.preventDefault();
      downloads.showModal();
    };
  }
  $('#dismiss').onclick = () => downloads.close();
  downloads.onclick = event => { if (event.target === downloads) downloads.close(); };
}

// The compatibility launcher remains available for older project scripts.
function setOS(os) {
  for (const button of $$('[data-os]')) button.setAttribute('aria-pressed', button.dataset.os === os);
  const windows = os === 'windows';
  const command = windows ? '.\\louvre.exe' : './louvre';
  const script = windows ? '.\\examples\\hello.luau' : 'examples/hello.luau';
  for (const action of ['dev', 'build']) $('#' + action).textContent = [command, action, script].join(' ');
  $('#build-web').textContent = [command, 'build', script, '--web', '--single-file'].join(' ');
  $('#web-output').textContent = windows ? 'examples\\dist\\web.html' : 'examples/dist/web.html';
  $('#output').textContent = windows ? 'examples\\dist\\hello.exe' :
    os === 'macos' ? 'examples/dist/hello.app' : 'examples/dist/hello';
}
for (const button of $$('[data-os]')) button.onclick = () => setOS(button.dataset.os);
const platform = navigator.userAgentData?.platform || navigator.platform;
setOS(/^Win/i.test(platform) ? 'windows' : /^Linux/i.test(platform) ? 'linux' : 'macos');

// Render the exact downloadable file, without inserting markup from its contents.
const source = $('#source');
const copyCode = $('[data-copy="source"]');
const codeByName = new Map();
function highlight(text) {
  const block = document.createDocumentFragment();
  const tokens = /"[^"]*"|\b(?:local|return|function|end)\b|\b\d+\b|\b\w+(?=\s*[({])/g;
  text.trimEnd().split('\n').forEach((line, i) => {
    const row = document.createElement('span');
    row.className = 'line';
    if (i) block.append('\n');
    let pos = 0;
    for (const match of line.matchAll(tokens)) {
      const word = match[0];
      const part = document.createElement('span');
      part.textContent = word;
      part.className = word.startsWith('"') ? 'str' : /^\d/.test(word) ? 'num' :
        ['local','return','function','end'].includes(word) ? 'kw' : 'func';
      row.append(line.slice(pos, match.index), part);
      pos = match.index + word.length;
    }
    row.append(line.slice(pos));
    block.append(row);
  });
  source.replaceChildren(block);
}

let active;
async function selectDemo(link) {
  const id = link.dataset.demo;
  active = id;
  for (const other of $$('[data-demo]')) {
    if (other === link) other.setAttribute('aria-current', 'true');
    else other.removeAttribute('aria-current');
    $('#' + other.dataset.demo).hidden = other !== link;
  }
  $('#window-title').textContent = {counter: 'Counter', greeting: 'Greeting', slider: 'Volume'}[id];
  $('#filename').textContent = id + '.luau';
  $('#script-download').href = link.href;
  source.parentElement.scrollTo(0, 0);
  copyCode.disabled = true;
  copyCode.classList.remove('done');
  source.textContent = '…';
  try {
    if (!codeByName.has(id)) {
      const response = await fetch(link.href);
      if (!response.ok) throw new Error('Script unavailable');
      codeByName.set(id, await response.text());
    }
    if (active !== id) return;
    highlight(codeByName.get(id));
    copyCode.disabled = false;
  } catch {
    if (active !== id) return;
    source.textContent = english ? 'Select the tab to retry.' : '点击示例标签重试。';
  }
}

for (const link of $$('[data-demo]')) {
  link.onclick = event => {
    if (event.ctrlKey || event.shiftKey || event.altKey || event.metaKey) return;
    event.preventDefault();
    selectDemo(link);
  };
}
selectDemo($('[data-demo="counter"]'));

// Small browser counterparts of the native controls. No user code is executed here.
const count = $('#count');
const nameInput = $('#name');
const volume = $('#volume');
$('#increment').onclick = () => { count.value = String(Number(count.value) + 1); };
nameInput.oninput = () => { $('#message').value = 'Bonjour, ' + nameInput.value + '!'; };
volume.oninput = () => { $('#percent').value = 'Volume ' + volume.value + '%'; };
$('#restart').onclick = () => {
  if (active === 'counter') count.value = '0';
  if (active === 'greeting') { nameInput.value = nameInput.defaultValue; nameInput.oninput(); }
  if (active === 'slider') { volume.value = volume.defaultValue; volume.oninput(); }
};
$('#restart').hidden = false;

let timer;
for (const button of $$('[data-copy]')) {
  button.hidden = false;
  button.onclick = async () => {
    const field = $('#' + button.dataset.copy);
    const notice = $('#feedback');
    clearTimeout(timer);
    for (const other of $$('[data-copy]')) other.classList.remove('done');
    try {
      await navigator.clipboard.writeText(field.textContent);
      button.classList.add('done');
      notice.textContent = english ? 'Copied to clipboard' : '已复制到剪贴板';
    } catch {
      const selection = window.getSelection();
      selection.selectAllChildren(field);
      notice.textContent = english ? 'Text selected. Copy it manually.' : '文本已选中，请手动复制。';
    }
    timer = setTimeout(() => {
      button.classList.remove('done');
      notice.textContent = '';
    }, 2200);
  };
}
