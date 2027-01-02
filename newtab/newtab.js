// Rook's new tab page. Put in place of the engine's own when the engine is installed.
// Suggestions and shortcuts come from the browser itself, the same ones the address bar uses.
import {SearchboxBrowserProxy} from 'chrome://resources/cr_components/searchbox/searchbox_browser_proxy.js';
import {MostVisitedPageCallbackRouter, MostVisitedPageHandlerFactory, MostVisitedPageHandlerRemote} from 'chrome://resources/cr_components/most_visited/most_visited.mojom-webui.js';

const ICONS = {
  search: ['M3 10a7 7 0 1 0 14 0a7 7 0 1 0 -14 0', 'M21 21l-6 -6'],
  world: ['M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0', 'M3.6 9h16.8', 'M3.6 15h16.8', 'M11.5 3a17 17 0 0 0 0 18', 'M12.5 3a17 17 0 0 1 0 18'],
  plus: ['M12 5v14', 'M5 12h14'],
  dots: ['M5 12h.01', 'M12 12h.01', 'M19 12h.01'],
  pencil: ['M4 20h4l10.5 -10.5a2.828 2.828 0 1 0 -4 -4l-10.5 10.5v4', 'M13.5 6.5l4 4'],
};
const $ = id => document.getElementById(id);
const make = (tag, text, set = {}) => Object.assign(document.createElement(tag), text ? {textContent: text} : {}, set);
function icon(name) {
  const s = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  s.setAttribute('viewBox', '0 0 24 24');
  for (const d of ICONS[name]) s.appendChild(document.createElementNS(s.namespaceURI, 'path')).setAttribute('d', d);
  return s;
}
const favicon = (url, size) => make('img', '', {alt: '', src: `chrome://favicon2/?size=${size}&scaleFactor=2x&showFallbackMonogram=&pageUrl=${encodeURIComponent(url)}`});

// Looks

const keep = {back: 'bars', clock: 'on', tiles: 'on', ...JSON.parse(localStorage.getItem('looks') || '{}')};
const BARS = [[34, 70], [58, 96], [22, 64], [46, 88], [70, 108], [30, 74], [52, 100], [18, 58], [64, 104], [40, 82], [26, 68], [56, 94], [36, 78]];

function look() {
  const photo = keep.back === 'photo' && localStorage.getItem('photo');
  document.body.className = photo ? 'photo' : keep.back === 'plain' ? 'plain' : 'bars';
  $('back').replaceChildren(...(photo ? [make('img', '', {alt: '', src: photo})] : BARS.map(([a, b]) => make('i', '', {style: `--a:${a}%;--b:${b}%`}))));
  $('clock').hidden = keep.clock !== 'on';
  $('tiles').hidden = keep.tiles !== 'on';
  document.querySelectorAll('[data-back]').forEach(b => b.setAttribute('aria-pressed', b.dataset.back === (photo ? 'photo' : keep.back === 'photo' ? 'bars' : keep.back)));
  $('clockOn').checked = keep.clock === 'on';
  $('tilesOn').checked = keep.tiles === 'on';
  tick();
}
function change(part) {
  Object.assign(keep, part);
  localStorage.setItem('looks', JSON.stringify(keep));
  look();
}
function tick() {
  $('clock').textContent = new Date().toLocaleTimeString([], {hour: 'numeric', minute: '2-digit'}).replace(/\s?[ap]\.?m\.?$/i, '');
}
setInterval(() => { if (!document.hidden) tick(); }, 2000);

/** Shrinks your picture so new tabs stay fast. It is kept on this PC only. */
async function usePhoto(file) {
  const pic = await createImageBitmap(file), scale = Math.min(1, 2560 / pic.width, 1600 / pic.height);
  const c = make('canvas', '', {width: pic.width * scale, height: pic.height * scale});
  c.getContext('2d').drawImage(pic, 0, 0, c.width, c.height);
  for (const quality of [.86, .7, .5]) {
    try { localStorage.setItem('photo', c.toDataURL('image/jpeg', quality)); return change({back: 'photo'}); } catch { /* Too big. Try a smaller one. */ }
  }
}
document.querySelectorAll('[data-back]').forEach(b => b.onclick = () => (b.dataset.back === 'photo' ? $('file').click() : change({back: b.dataset.back})));
$('file').onchange = () => { if ($('file').files[0]) usePhoto($('file').files[0]).catch(() => {}); };
$('clockOn').onchange = e => change({clock: e.target.checked ? 'on' : 'off'});
$('tilesOn').onchange = e => change({tiles: e.target.checked ? 'on' : 'off'});
$('open').append(icon('pencil'));
$('open').onclick = () => $('customise').showModal();
$('customise').onclick = e => { if (e.target === $('customise')) $('customise').close(); };
look();

// Search

const {handler, callbackRouter} = SearchboxBrowserProxy.getInstance();
const words = $('words'), KEYBOARD = 1;
let result = null, chosen = -1, asked = 0, typed = '', enter = null;
$('box').prepend(icon('search'));

function ask() {
  typed = words.value;
  enter = null;
  if (!typed.trim()) return close();
  handler.queryAutocomplete(++asked, null, typed, true, words.selectionStart ?? typed.length, 0, false, '', KEYBOARD);
}
function close() {
  result = null;
  chosen = -1;
  $('found').hidden = true;
  words.setAttribute('aria-expanded', 'false');
  handler.stopAutocomplete(true);
}
function mark(i) {
  chosen = i;
  [...$('found').children].forEach((li, n) => { li.classList.toggle('on', n === i); li.setAttribute('aria-selected', n === i); });
}
function visit(i, keys, button = 0) {
  const m = result?.matches[i];
  if (m) handler.openAutocompleteMatch(result.sequenceId, i, m.destinationUrl, true, button, {altKey: keys.altKey, ctrlKey: keys.ctrlKey, metaKey: keys.metaKey, shiftKey: keys.shiftKey}, false);
}
callbackRouter.autocompleteResultChanged.addListener(r => {
  if (r.queryId !== asked || !typed.trim()) return;
  result = r;
  $('found').replaceChildren(...r.matches.slice(0, 8).map((m, i) => {
    const li = make('li', '', {role: 'option'});
    li.hidden = m.isHidden;
    li.append(m.isSearchType ? icon('search') : favicon(m.destinationUrl, 18), make('span', m.suggestTemplate.primaryText.text), make('small', m.isSearchType ? '' : m.suggestTemplate.secondaryText?.text ?? ''));
    li.onmousemove = () => mark(i);
    li.onmousedown = e => e.preventDefault();
    li.onclick = e => visit(i, e);
    li.onauxclick = e => { if (e.button === 1) visit(i, e, 1); };
    return li;
  }));
  mark(0);
  $('found').hidden = !r.matches.length;
  words.setAttribute('aria-expanded', String(!!r.matches.length));
  if (enter) visit(0, enter);
});
words.oninput = ask;
words.onfocus = () => { if (words.value) ask(); };
words.onblur = close;
words.onkeydown = e => {
  const n = result?.matches.length ?? 0;
  if (e.key === 'Enter' && !e.isComposing) {
    // Enter can come before the browser has answered. What is listed then belongs to an earlier, shorter text.
    if (n && result.queryId === asked && typed === words.value) visit(Math.max(chosen, 0), e);
    else { ask(); enter = e; }
  } else if (e.key === 'Escape') {
    if (n) close(); else words.value = '';
  } else if (n && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
    e.preventDefault();
    const shown = Math.min(n, 8);
    mark((chosen + (e.key === 'ArrowDown' ? 1 : shown - 1)) % shown);
  }
};

// Shortcuts

const tiles = new MostVisitedPageHandlerRemote(), fromBrowser = new MostVisitedPageCallbackRouter();
MostVisitedPageHandlerFactory.getRemote().createPageHandler(fromBrowser.$.bindNewPipeAndPassRemote(), tiles.$.bindNewPipeAndPassReceiver());
let editing = null;

function edit(tile) {
  editing = tile;
  $('shortcutTitle').textContent = tile ? 'Edit shortcut' : 'Add shortcut';
  $('url').value = tile ? tile.url : '';
  $('name').value = tile ? tile.title : '';
  $('problem').textContent = '';
  $('remove').hidden = !tile;
  $('shortcut').showModal();
}
fromBrowser.setMostVisitedInfo.addListener(info => {
  const list = info.tiles.slice(0, 10).map(tile => {
    const d = make('div', '', {className: 'tile'}), a = make('a', '', {href: tile.url, title: tile.title}), i = make('i');
    i.append(favicon(tile.url, 26));
    a.append(i, make('span', tile.title));
    d.append(a);
    if (info.customLinksEnabled) {
      const b = make('button', '', {className: 'edit', title: 'Edit', ariaLabel: 'Edit ' + tile.title, onclick: () => edit(tile)});
      b.append(icon('dots'));
      d.append(b);
    }
    return d;
  });
  if (info.customLinksEnabled && list.length < 10) {
    const d = make('div', '', {className: 'tile'}), b = make('button', '', {id: 'add', onclick: () => edit(null)}), i = make('i');
    i.append(icon('plus'));
    b.append(i, make('span', 'Add shortcut'));
    d.append(b);
    list.push(d);
  }
  $('tiles').replaceChildren(...list);
});
tiles.updateMostVisitedInfo();
document.addEventListener('visibilitychange', () => { if (!document.hidden) tiles.updateMostVisitedInfo(); });

$('shortcut').querySelector('form').onsubmit = async e => {
  e.preventDefault();
  const text = $('url').value.trim();
  let url;
  try { url = new URL(/^[a-z][a-z0-9+.-]*:\/\//i.test(text) ? text : 'https://' + text); } catch { /* Said below. */ }
  if (!url || !/^https?:$/.test(url.protocol) || !text) { $('problem').textContent = 'That isn\u2019t a web address.'; return; }
  const title = $('name').value.trim() || url.hostname.replace(/^www\./, '');
  const {success} = editing ? await tiles.updateMostVisitedTile(editing, url.href, title) : await tiles.addMostVisitedTile(url.href, title);
  if (success) $('shortcut').close();
  else $('problem').textContent = 'You already have a shortcut to this address.';
};
$('remove').onclick = () => { tiles.deleteMostVisitedTile(editing); $('shortcut').close(); };
$('cancel').onclick = () => $('shortcut').close();
