// Render a bounded subset of the native snapshot. User data is text and typed fields only.
const svgNS = 'http://www.w3.org/2000/svg';
const svg = tag => document.createElementNS(svgNS, tag);
const el = tag => document.createElement(tag);
const num = (n, fallback = 0) => typeof n === 'number' && Number.isFinite(n) ? Math.min(4096, Math.max(-4096, n)) : fallback;
const px = n => num(n) + 'px';
const color = (s, fallback = '') => typeof s === 'string' && /^#[0-9a-f]{6}([0-9a-f]{2})?$/i.test(s) ? s : fallback;
const text = (v, fallback = '') => typeof v === 'string' || typeof v === 'number' ? String(v) : fallback;
const children = node => Object.keys(node || {}).filter(k => /^[1-9][0-9]*$/.test(k)).map(k => node[k]);
const flex = v => ({start:'flex-start', end:'flex-end', center:'center', 'space-between':'space-between'})[v];
const layout = ['padding','margin','gap','width','height','top','left','border_width','border_radius','font_size'];
const camel = key => key.replace(/_([a-z])/g, (_, letter) => letter.toUpperCase());

function styleElement(control, item) {
  const s = item.style || {};
  const css = control.style;
  css.cssText = '';
  css.color = color(s.color);
  css.backgroundColor = color(s.background);
  css.borderColor = color(s.border_color);
  css.setProperty('--sim-hover', color(s.hover_background, color(s.background, 'transparent')));
  css.setProperty('--sim-down', color(s.active_background, color(s.background, 'transparent')));
  css.accentColor = color(s.color);
  if (typeof s.opacity === 'number') css.opacity = String(num(s.opacity));
  if (s.font_weight) css.fontWeight = String(num(s.font_weight, 400));
  if (s.position === 'absolute') css.position = 'absolute';
  if (s.grow) css.flex = '1 1 0';
  if (s.wrap) css.flexWrap = 'wrap';
  if (s.align_items) css.alignItems = flex(s.align_items) || '';
  if (s.justify_content) css.justifyContent = flex(s.justify_content) || '';
  if (s.overflow === 'scroll') css.overflow = 'auto';
  for (const key of layout) {
    if (s[key] !== undefined) css[camel(key)] = px(s[key]);
  }
  if (s.flex_direction === 'row') css.flexDirection = 'row';
  if (s.gradient && color(s.gradient.from) && color(s.gradient.to)) {
    css.backgroundImage = 'linear-gradient(' + num(s.gradient.angle) + 'deg,' + s.gradient.from + ',' + s.gradient.to + ')';
  }
  if (s.box_shadow) {
    css.boxShadow = children(s.box_shadow).slice(0, 6).map(b =>
      [px(b.x), px(b.y), px(Math.min(60, num(b.blur))), px(b.spread), color(b.color, '#000000')].join(' ')).join(',');
  }
}

function animate(node, cfg) {
  if (!cfg || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
  const frame = v => {
    if (cfg.property === 'rotation') return {transform:'rotate(' + num(v) + 'deg)'};
    if (cfg.property === 'translate_y') return {transform:'translateY(' + px(v) + ')'};
    return {opacity:Math.min(1, Math.max(0, num(v)))};
  };
  const effect = node.animate([frame(cfg.from), frame(cfg.to)], {
    duration:Math.max(50, Math.min(60000, Number(cfg.duration_ms) || 300)),
    iterations:cfg.repeat_forever ? Infinity : 1, delay:num(cfg.delay_ms), fill:'both',
    easing:cfg.repeat_forever ? 'linear' : 'ease-out',
  });
  if (cfg.running === false) effect.pause();
}

function draw(parent, item) {
  let shape;
  const set = (key, val) => shape.setAttribute(key, String(val));
  const group = svg('g');
  group.setAttribute('transform', 'translate(' + num(item.x) + ',' + num(item.y) + ')');
  parent.append(group);
  if (item.kind === 'Group') {
    shape = svg('g');
    children(item).forEach(child => draw(shape, child));
  } else if (item.kind === 'Rect') {
    shape = svg('rect');
    set('width', num(item.width)); set('height', num(item.height)); set('rx', num(item.radius));
  } else if (item.kind === 'Circle') {
    shape = svg('circle'); set('r', num(item.radius));
  } else if (item.kind === 'Path') {
    shape = svg(item.closed === false ? 'polyline' : 'polygon');
    set('points', children(item.points).map(p => num(p[1]) + ',' + num(p[2])).join(' '));
  } else {
    throw Error('Canvas 内仅支持 Group、Rect、Circle 和 Path。');
  }
  if (item.kind !== 'Group') {
    set('fill', color(item.fill, 'none'));
    set('stroke', color(item.stroke, 'none'));
    set('stroke-width', num(item.stroke_width, 1));
    set('opacity', num(item.alpha, 1));
  }
  animate(shape, item.animate);
  group.append(shape);
}

function create(item, fire) {
  let c;
  switch (item.kind) {
    case 'Div': return el('div');
    case 'Text': return el('output');
    case 'Input':
      c = el(item.multiline ? 'textarea' : 'input');
      c.autocomplete = 'off';
      c.maxLength = 4096;
      c.oncompositionstart = () => { c.composing = true; };
      c.oncompositionend = () => { c.composing = false; c.oninput(); };
      c.oninput = () => {
        if (c.composing || c.sent === c.value) return;
        c.sent = c.value;
        fire('text', c.value);
      };
      c.onkeydown = e => {
        if (e.isComposing || c.composing || e.key !== 'Enter' || (item.multiline && !(e.ctrlKey || e.metaKey))) return;
        e.preventDefault();
        fire('submit', c.value);
      };
      return c;
    case 'Button':
    case 'Tab':
      c = el('button'); c.type = 'button';
      c.onclick = () => fire('press');
      return c;
    case 'Checkbox':
    case 'Toggle': {
      c = el('label');
      const box = el('input');
      box.type = 'checkbox';
      if (item.kind === 'Toggle') box.setAttribute('role', 'switch');
      box.onchange = () => fire('press');
      c.append(box, el('span'));
      return c;
    }
    case 'Slider':
      c = el('input'); c.type = 'range';
      c.oninput = () => fire('value', c.valueAsNumber);
      return c;
    case 'Progress': return el('progress');
    case 'Canvas': return svg('svg');
    case 'Image':
    case 'Slot':
    case 'VirtualList':
    case 'Table': throw Error(item.kind + ' 需要资源项目或桌面宿主，请使用本地 CLI。');
    default: throw Error('网页预览无法显示 ' + text(item.kind, '该节点') + '，请检查返回的控件。');
  }
}

// Reuse DOM nodes at stable positions. Keep selection, composition and scroll between events.
function update(parent, index, item, send) {
  if (!item || typeof item !== 'object') throw Error('每个子节点都需要返回 UI 控件。');
  if (item.__slot) throw Error('Slot 需要桌面宿主。');
  let node = parent.children[index];
  const key = JSON.stringify([item.kind, item.id, item.multiline]);
  if (node?.dataset.key !== key) {
    const next = create(item, (event, value) => send(event, item.id, value));
    next.dataset.key = key;
    next.dataset.kind = text(item.kind);
    if (item.id) next.dataset.control = text(item.id);
    if (node) node.replaceWith(next);
    else parent.append(next);
    node = next;
    if (item.autofocus) node.focus({preventScroll:true});
  }
  const control = node.tagName === 'LABEL' ? node.firstElementChild : node;
  if (item.label) control.setAttribute('aria-label', text(item.label));
  else if (item.kind === 'Input' || item.kind === 'Slider' || item.kind === 'Progress') {
    control.setAttribute('aria-label', text(item.placeholder, item.kind));
  } else control.removeAttribute('aria-label');
  if ('disabled' in control) control.disabled = Boolean(item.disabled);
  styleElement(node, item);
  const animation = JSON.stringify(item.animate);
  if (node.lastAnimation !== animation) {
    node.lastAnimation = animation;
    node.getAnimations().forEach(effect => effect.cancel());
    animate(node, item.animate);
  }
  switch (item.kind) {
    case 'Div': {
      const items = children(item);
      items.forEach((child, i) => update(node, i, child, send));
      while (node.children.length > items.length) node.lastElementChild.remove();
      break;
    }
    case 'Text':
    case 'Button':
    case 'Tab':
      if (node.textContent !== text(item.text)) node.textContent = text(item.text);
      if (item.kind === 'Tab') node.setAttribute('aria-pressed', String(Boolean(item.checked)));
      break;
    case 'Input':
      node.placeholder = text(item.placeholder);
      if (!node.composing && node.value !== text(item.value)) node.value = text(item.value);
      node.sent = node.value;
      break;
    case 'Toggle':
    case 'Checkbox':
      control.checked = !!item.checked;
      node.lastElementChild.textContent = text(item.text);
      break;
    case 'Slider':
      node.min = String(num(item.min));
      node.max = String(num(item.max, 100));
      node.value = String(num(item.value));
      break;
    case 'Progress': {
      const low = num(item.min);
      node.max = Math.max(.01, num(item.max, 100) - low);
      node.value = num(item.value) - low;
      break;
    }
    case 'Canvas':
      node.setAttribute('viewBox', '0 0 ' + num(item.style.width, 300) + ' ' + num(item.style.height, 150));
      node.setAttribute('role', 'img');
      node.replaceChildren();
      children(item).forEach(child => draw(node, child));
      break;
  }
}

export function render(box, frame, send) {
  const body = box.querySelector('.sim-body');
  const window = box.querySelector('.sim-window');
  const actualWidth = Math.min(1100, Math.max(160, num(frame.width, 380)));
  const actualHeight = Math.min(800, Math.max(60, num(frame.height, 200)));
  window.style.width = px(actualWidth);
  window.style.setProperty('--sim-accent', color(frame.theme?.accent, '#2456c8'));
  body.style.minHeight = px(actualHeight);
  body.style.background = color(frame.theme?.background, '#f3f6fb');
  box.querySelector('.sim-title').textContent = text(frame.title, 'Louvre UI');
  update(body, 0, frame.root, send);
  const content = box.querySelector('.sim-log');
  const log = Object.values(frame.log || {});
  content.textContent = log.join('\n');
  content.hidden = log.length === 0;
}
