// Bringing things over from another browser. Used by the first setup and by import.html.

const KINDS = [
  ['bookmarks', 'bookmark', 'Bookmarks', 'With their folders'],
  ['history', 'history', 'History', 'With dates and times'],
  ['cookies', 'cookie', 'Sign-ins and cookies', 'Keeps you signed in to most sites'],
  ['passwords', 'key', 'Passwords', ''],
  ['forms', 'letters', 'Form entries', 'Things you typed into forms before'],
  ['addresses', 'home', 'Addresses, emails and phone numbers', ''],
  ['cards', 'card', 'Payment cards', 'Without the security codes'],
  ['settings', 'sliders', 'Settings', ''],
];
/** Where each browser keeps its "Export passwords" button. */
const EXPORT = {
  chrome: 'chrome://password-manager/settings', brave: 'brave://password-manager/settings', edge: 'edge://wallet/passwords',
  opera: 'opera://password-manager/settings', operagx: 'opera://password-manager/settings', operaair: 'opera://password-manager/settings', vivaldi: 'vivaldi://password-manager/settings',
};
const PLACES = { bookmarks: ['bookmark', 'bookmarks'], history: ['page in your history', 'pages in your history'], cookies: ['cookie', 'cookies'], passwords: ['password', 'passwords'] };
const many = (n, [one, more]) => `${n.toLocaleString()} ${n === 1 ? one : more}`;

/**
 * Draws the steps into `root`. `changed` is called whenever the buttons around it need another look.
 * The caller asks `label()`, `ready()` and `back()`, and calls `next()`, which gives true when it is finished.
 */
function importer(root, changed) {
  let view = 'list', browsers = null, browser = null, profile = 0, seen = null, picked = new Set(), skip = new Set(), problem = '', file = null, busy = false;

  const head = (ic, title, note) => {
    const h = make('div', '', { className: 'head' });
    h.append(icon(ic), make('h1', title));
    if (note) h.append(make('p', note));
    return h;
  };
  const show = (...parts) => { root.replaceChildren(...parts.filter(Boolean)); changed(); };
  const option = (type, ic, title, note, set) => {
    const o = make('label', '', { className: 'option' + (type === 'checkbox' ? ' tick' : '') }), t = make('span');
    t.append(make('b', title), note || '');
    o.append(make('input', '', { type, ...set }), icon(ic), t);
    if (type === 'checkbox') o.append(icon('check', 'mark'));
    return o;
  };

  const views = {
    list() {
      if (!browsers) return show(head('download', 'Import your browser data', 'Looking for browsers'));
      if (!browsers.length) return show(head('download', 'No other browser found', 'Rook can import from Chrome, Edge, Brave, Opera, Opera GX, Opera Air, Vivaldi and other Chromium browsers.'));
      const box = make('div', '', { className: 'options', role: 'radiogroup', ariaLabel: 'Browser' });
      for (const b of browsers) {
        const note = [b.profiles.length > 1 ? `${b.profiles.length} profiles` : '', b.open ? 'Open right now' : ''].filter(Boolean).join('. ');
        box.append(option('radio', 'world', b.name, note, { name: 'browser', value: b.id, checked: b === browser, onchange: () => { browser = b; profile = 0; views.list(); root.querySelector(':checked')?.focus(); } }));
        if (b === browser && b.profiles.length > 1) {
          const s = make('select', '', { ariaLabel: 'Profile', onchange: () => { profile = s.selectedIndex; } });
          b.profiles.forEach(p => s.append(make('option', p)));
          s.selectedIndex = profile;
          box.append(s);
        }
      }
      show(head('download', 'Import your browser data', 'We found these browsers on your computer. Which one would you like to import from?'), box, error());
    },

    reading() {
      show(head('search', `Checking ${browser.name}`, 'Rook makes a copy and looks for anything suspicious. Nothing in the other browser is changed.'), make('div', '', { className: 'wait', role: 'progressbar', ariaLabel: 'Checking' }));
    },

    pick() {
      const have = KINDS.filter(([id]) => seen.found[id]), able = have.filter(([id]) => seen.found[id].count).map(k => k[0]);
      const box = make('div', '', { className: 'options small' });
      if (able.length > 1) {
        box.append(option('checkbox', 'checked', 'Everything', '', { checked: able.every(id => picked.has(id)), onchange: e => { picked = new Set(e.target.checked ? able : []); views.pick(); } }));
      }
      for (const [id, ic, name, note] of have) {
        const f = seen.found[id];
        box.append(option('checkbox', ic, f.count ? `${name} (${f.count.toLocaleString()})` : name, explain(id, f, note), {
          disabled: !f.count, checked: picked.has(id), onchange: e => { e.target.checked ? picked.add(id) : picked.delete(id); views.pick(); },
        }));
      }
      const flags = flagged().length;
      const check = make('p', flags ? `${many(flags, ['thing', 'things'])} to look at before importing` : 'Safety check: nothing suspicious found', { className: 'checked' + (flags ? ' warn' : '') });
      check.prepend(icon(flags ? 'alert' : 'shieldCheck'));
      show(head('checked', `What should come over from ${seen.name}?`), check, box, seen.found.passwords?.sealed || seen.found.cookies?.open ? help() : null, others(), error());
    },

    check() {
      const box = make('div', '', { className: 'flags' });
      for (const f of flagged()) {
        const row = make('div', '', { className: 'flag' + (f.sure ? ' sure' : '') }), t = make('span');
        t.append(make('i', f.sure ? 'Known to be dangerous' : 'Worth a look'), make('b', f.title), f.note);
        if (f.url) t.append(make('code', f.url.slice(0, 160)));
        row.append(icon(f.sure ? 'shieldX' : 'alert'), t);
        if (f.id) {
          const b = make('div', '', { className: 'seg', role: 'group' });
          for (const [label, on] of [['Import anyway', !skip.has(f.id)], ['Skip', skip.has(f.id)]]) {
            const x = make('button', label, { onclick: () => { label === 'Skip' ? skip.add(f.id) : skip.delete(f.id); views.check(); } });
            x.setAttribute('aria-pressed', on);
            b.append(x);
          }
          row.append(b);
        } else row.append(make('span', 'Not imported', { className: 'never' }));
        box.append(row);
      }
      show(head('shield', 'Look at these first', 'You decide what comes with you. Rook has run none of it.'), box, error());
    },
  };

  function error() {
    return problem ? make('p', problem, { className: 'warn', role: 'alert' }) : null;
  }

  function explain(id, f, note) {
    const who = seen.name;
    if (id === 'cookies' && f.open) return `Close ${who} first, because it keeps them locked while it is open.`;
    if (id === 'cookies' && f.sealed) return f.count ? `${f.sealed.toLocaleString()} more are locked to ${who} and stay there.` : `${who} locks these so that no other program can open them. You’ll sign in to your sites again.`;
    if (id === 'passwords') return file?.taken ? `${file.count.toLocaleString()} from the file you exported` : f.sealed ? `${f.count ? f.sealed.toLocaleString() + ' more are' : f.sealed.toLocaleString() + ' are'} locked to ${who}. You can still bring them, see below.` : note;
    if (id === 'cards' && f.sealed) return f.count ? `${f.sealed.toLocaleString()} more are locked to ${who} and stay there.` : `Locked to ${who}. Add them again in Rook’s settings.`;
    if (id === 'settings') return f.names.join(', ');
    return note;
  }

  /** What the safety check found. `sure` means it is on the list of known dangerous sites. */
  function flagged() {
    const list = seen.sites.map(s => ({ id: 'site:' + s.host, sure: true, title: s.host, note: `On the list of sites that spread malware. Found in ${Object.entries(s.places).map(([p, n]) => many(n, PLACES[p])).join(', ')}.` }));
    for (const c of seen.code) {
      const { can = [], danger } = scanBookmark(c.url) || {};
      list.push({ id: 'bookmark:' + c.url, bad: danger, title: c.title || 'Bookmark with no name', url: c.url, note: `This bookmark is a piece of code, not a page. ${can.length ? can.join('. ') + '.' : 'Nothing harmful stands out in it.'}` });
    }
    for (const p of seen.programs) list.push({ id: 'bookmark:' + p.url, title: p.title || 'Bookmark with no name', url: p.url, note: 'This bookmark downloads a program when you click it.' });
    for (const s of seen.settings) list.push({ sure: s.kind === 'start', title: s.kind === 'start' ? 'Dangerous start page' : 'Traffic sent through another server', url: s.url, note: s.kind === 'start' ? 'Something may have changed it. Scan this PC for viruses.' : 'Fine if you or your workplace set this up. Otherwise something may have changed it.' });
    for (const e of seen.extensions.filter(e => !e.store)) list.push({ title: e.name, note: `An extension that didn’t come from the store. ${extensionCan(e.may).join('. ')}`.trim() });
    return list;
  }

  function others() {
    const from = seen.extensions.filter(e => e.store);
    if (!from.length) return null;
    const d = make('details'), list = make('ul');
    d.append(make('summary', `${many(from.length, ['extension', 'extensions'])} to add again yourself`), make('p', 'Extensions aren’t copied. Each link opens its page in the Chrome Web Store.'));
    for (const e of from) {
      const li = make('li'), a = make('button', e.name, { className: 'plain', onclick: () => chrome.tabs.create({ url: 'https://chromewebstore.google.com/detail/' + e.id, active: false }) });
      a.append(icon('out'));
      li.append(a, make('small', extensionCan(e.may)[0] || ''));
      list.append(li);
    }
    d.append(list);
    return d;
  }

  /** What can be done about passwords and cookies that only the other browser can open. */
  function help() {
    const box = make('div', '', { className: 'help' }), who = seen.name;
    if (seen.found.cookies?.open) {
      const again = make('div', '', { className: 'buttons' });
      again.append(make('button', `${who} is closed now`, { onclick: read }));
      box.append(make('b', 'Sign-ins and cookies'), make('p', `Close every ${who} window, then press the button.`), again);
    }
    if (!seen.found.passwords?.sealed) return box;
    box.append(make('b', `Passwords locked to ${who}`));
    if (file?.taken) {
      box.append(make('p', file.gone ? 'The file is deleted.' : 'Rook has them. Delete the file now, because anyone who opens it can read your passwords.'));
      if (!file.gone) {
        const b = make('div', '', { className: 'buttons' });
        b.append(make('button', 'Delete the file', { className: 'main', onclick: async () => { await ask(() => rook('/import/file/delete', true).then(() => { file.gone = true; })); } }));
        box.append(b);
      }
      return box;
    }
    const at = EXPORT[browser.id], steps = make('ol');
    const first = make('li', `Open ${who} and go to ${at ? '' : 'its password settings.'}`);
    if (at) first.append(make('code', at), make('button', 'Copy', { className: 'plain', onclick: e => { navigator.clipboard.writeText(at); e.target.textContent = 'Copied'; } }));
    steps.append(first, make('li', 'Choose Export or Download file, and save it in your Downloads folder.'), make('li', 'Come back here and press the button.'));
    const b = make('div', '', { className: 'buttons' });
    b.append(make('button', 'Find the file', { id: 'findFile', onclick: () => ask(findFile) }));
    box.append(steps, b);
    return box;
  }

  async function findFile() {
    const f = await rook('/import/file', true);
    if (!f) { problem = 'There is no new password file in Downloads, Documents or on the desktop.'; return; }
    await rook('/import/file/take', true);
    file = { ...f, taken: true };
    seen.found.passwords.count = Math.max(seen.found.passwords.count, f.count);
    picked.add('passwords');
  }

  async function ask(job) {
    problem = '';
    try { await job(); } catch (e) { problem = why(e); }
    views[view]();
  }

  async function read() {
    view = 'reading';
    busy = true;
    problem = '';
    views.reading();
    try {
      seen = await rook('/import/look', { id: browser.id, profile });
      picked = new Set(KINDS.map(k => k[0]).filter(id => seen.found[id]?.count));
      // Known dangers, and code that looks like it steals something, start as "Skip". The rest starts as "Import anyway".
      skip = new Set(flagged().filter(f => (f.sure || f.bad) && f.id).map(f => f.id));
      file = null;
      view = 'pick';
    } catch (e) {
      problem = why(e);
      view = 'list';
    }
    busy = false;
    views[view]();
  }

  rook('/import/find', true).then(b => { browsers = b; views.list(); }, e => { browsers = []; problem = why(e); views.list(); });
  views.list();

  return {
    label: () => (view === 'pick' && !picked.size ? 'Import nothing' : 'Next'),
    ready: () => !busy && (view !== 'list' || !!browser),
    /** False when there is nothing to go back to. */
    back() {
      if (view === 'list' || busy) return false;
      view = view === 'check' ? 'pick' : 'list';
      views[view]();
      return true;
    },
    async next() {
      if (view === 'list') { await read(); return false; }
      if (view === 'pick' && picked.size && flagged().length) { view = 'check'; views.check(); return false; }
      try {
        if (picked.size) await rook('/import/plan', { kinds: [...picked], skip: [...skip] });
        else await rook('/import/cancel', true);
        return true;
      } catch (e) { problem = why(e); views[view](); return false; }
    },
    picked: () => picked,
    leave: () => { picked = new Set(); return rook('/import/cancel', true).catch(() => {}); },
  };
}

/** What came over, after the restart. */
async function importResult(root) {
  const r = await rook('/import/result', true);
  if (!r?.done) return false;
  const rows = make('div', '', { className: 'options small' }), failed = Object.entries(r.problems || {});
  for (const [id, ic, name] of KINDS) {
    if (!(id in r.done)) continue;
    const o = make('div', '', { className: 'option' }), t = make('span');
    t.append(make('b', name), r.done[id] ? `${r.done[id].toLocaleString()} brought over` : 'You already had all of these');
    o.append(icon(ic), t);
    rows.append(o);
  }
  for (const [id, text] of failed) {
    const o = make('div', '', { className: 'option' }), t = make('span', '', { className: 'warn' });
    t.append(make('b', KINDS.find(k => k[0] === id)?.[2] || id), text);
    o.append(icon('alert'), t);
    rows.append(o);
  }
  const h = make('div', '', { className: 'head' });
  h.append(icon(failed.length ? 'alert' : 'checked'), make('h1', failed.length ? 'Some of it couldn’t come over' : 'Your things are here'),
    make('p', `From ${r.name}.` + (r.skipped ? ` ${many(r.skipped, ['item', 'items'])} skipped, as you chose.` : '')));
  root.replaceChildren(h, rows);
  await rook('/import/seen', true).catch(() => {});
  return true;
}

// The page of its own. In the setup, setup.js takes care of the buttons.
if (document.body.dataset.page === 'import') {
  drawIcons();
  drawBars($('bars'));
  $('bars').classList.add('dim');
  const close = () => chrome.tabs.getCurrent(t => chrome.tabs.remove(t.id));
  if (location.hash === '#done') {
    importResult($('import')).then(ok => {
      $('next').lastChild.textContent = ok ? 'Done' : 'Close';
      $('next').disabled = false;
      if (!ok) $('import').replaceChildren(make('h1', 'Nothing was imported'));
    });
    $('back').hidden = true;
    $('next').onclick = close;
  } else {
    const it = importer($('import'), () => queueMicrotask(() => {
      $('next').disabled = !it.ready();
      $('next').lastChild.textContent = it.label() === 'Next' ? 'Next' : 'Close';
    }));
    $('back').onclick = () => { if (!it.back()) it.leave().then(close); };
    $('next').onclick = async () => {
      if (!(await it.next())) return;
      if (!it.picked().size) return close();
      $('import').replaceChildren(make('div', '', { className: 'head' }));
      $('import').firstChild.append(icon('refresh'), make('h1', 'Restart to finish'), make('p', 'Your things come over while Rook is closed. Your tabs will come back.'));
      $('next').lastChild.textContent = 'Restart Rook';
      $('back').hidden = true;
      $('next').onclick = () => { $('next').disabled = true; restartRook().catch(e => { $('import').append(make('p', why(e), { className: 'warn' })); }); };
    };
  }
}
