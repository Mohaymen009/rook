// Shows the things waiting for an answer, one at a time.
/** A box of facts, each with an icon. */
function facts(items) {
  const box = make('div', '', { className: 'facts' });
  for (const [ic, text, cls] of items) {
    const d = make('div', '', { className: cls || '' });
    d.append(icon(ic), make('span', text));
    box.append(d);
  }
  return box;
}

const KINDS = {
  bookmark: h => ({
    icon: 'bookmark',
    title: h.site ? 'This bookmark leads to a dangerous site' : h.code.danger ? 'This bookmark could steal from you' : 'This bookmark contains code',
    warn: !!h.site || h.code.danger,
    body: [
      make('p', h.site
        ? `\u201c${h.title || h.site}\u201d goes to ${h.site}, which is on a list of malware and scam sites.`
        : `\u201c${h.title || 'No name'}\u201d isn\u2019t a normal link. Clicking it runs code on the page you have open, with access to everything you can see and do there.`),
      ...(h.code && (h.code.can.length || h.code.hosts.length) ? [facts([...h.code.can.map(c => ['alert', c, 'warn']), ...(h.code.hosts.length ? [['world', 'Mentions ' + h.code.hosts.join(', ')]] : [])])] : []),
      ...(h.code ? [make('p', 'Keep it only if you know who wrote it. This check can\u2019t spot every trick.'), make('pre', h.url.slice(0, 4000))] : []),
    ],
    buttons: [
      ['Remove', 'main', () => {}],
      ['Always allow', '', async () => {
        await allow('allowedBookmarks', { key: h.key, name: h.title || h.url.slice(0, 60) });
        const place = { title: h.title, url: h.url };
        await chrome.bookmarks.create({ ...place, parentId: h.parentId, index: h.index }).catch(() => chrome.bookmarks.create(place));
      }],
    ],
  }),
  extension: h => ({
    icon: 'puzzle',
    title: `Allow \u201c${h.title}\u201d?`,
    body: [make('p', 'Rook is keeping this extension off. If you allow it, it can:'), facts(h.can.map(c => ['key', c])), make('p', 'Many good extensions need this. Allow it only if you trust who made it.')],
    buttons: [
      ['Always allow', 'main', async () => {
        await allow('allowedExtensions', { key: h.key, name: h.title });
        await chrome.management.setEnabled(h.key, true);
      }],
      ['Keep it off', '', () => {}],
      ['Remove', '', () => chrome.management.uninstall(h.key)],
    ],
  }),
  download: h => ({
    icon: 'download',
    title: `Keep ${h.title}?`,
    warn: h.disguised,
    body: [
      ...(h.disguised ? [make('p', 'Its name is made to look like a document or picture, but it is a program. This is a common way to spread viruses.', { className: 'warn' })] : []),
      make('p', 'This file can run programs on your PC. Keep it only if you meant to download it.'),
      facts([
        ['world', `From ${h.from || 'an unknown place'}`],
        h.signer ? ['shieldCheck', `Signed by ${h.signer}`] : ['alert', h.checked ? 'Nobody has signed it, so there is no proof of who made it' : 'Rook couldn\u2019t check who made it', 'warn'],
      ]),
    ],
    buttons: [
      ['Delete', h.signer && !h.disguised ? '' : 'main', () => chrome.downloads.removeFile(h.id)],
      ['Keep', h.signer && !h.disguised ? 'main' : '', () => {}],
      ...(h.from && !h.disguised ? [[`Always allow from ${h.from}`, '', () => allow('allowedSources', { key: h.from, name: h.from })]] : []),
    ],
  }),
  malware: h => ({
    icon: 'shieldX',
    title: 'Rook stopped a dangerous download',
    warn: true,
    body: [make('p', `${h.title} from ${h.from || 'an unknown place'} is on a list of files known to carry malware. It wasn\u2019t kept.`)],
    buttons: [['OK', 'main', () => {}]],
  }),
};

async function show() {
  const held = await load('held', []), h = held[0];
  if (!h) return window.close();
  const k = KINDS[h.kind](h), buttons = make('div', '', { className: 'buttons' });
  for (const [label, cls, act] of k.buttons) buttons.append(make('button', label, { className: cls, onclick: async () => {
    try { await act(); } catch (e) { $('message').textContent = why(e); return; }
    $('message').textContent = '';
    await save('held', (await load('held', [])).filter(x => x.key !== h.key));
    show();
  } }));
  const badge = make('div', '', { className: 'badge' + (k.warn ? ' warn' : '') });
  badge.append(icon(k.icon));
  $('item').replaceChildren(badge, make('h1', k.title), ...k.body, buttons);
  // The window is as tall as what it says.
  const win = await chrome.windows.getCurrent();
  const height = Math.min(Math.ceil($('item').getBoundingClientRect().bottom) + 30 + outerHeight - innerHeight, 760);
  if (win.type === 'popup') chrome.windows.update(win.id, { height }).catch(() => {});
}
show();
