const BLOCK = [[3, 'Ask'], [2, 'Block']], ALLOW = [[1, 'Allow'], [2, 'Block']];
const UBLOCK = 'chrome-extension://blockjmkbacgjkknlgpkjjiijinjdanf/dashboard.html';

const CHOICES = [
  ['speed', 'bolt', 'Speed', 'Finds sites faster and asks less.'],
  ['privacy', 'shieldLock', 'Maximum privacy and security', 'The strictest settings. Clears history when Rook closes. Heavy sites run slower.'],
  ['security', 'shieldCheck', 'Security', 'Checks programs and extensions first and blocks notifications. Sites run at full speed.'],
];

// A setting: [id, icon, name, explanation, options]. Without options it is a switch; `{on, off}` says what the switch stands for.
// A link: {icon, name, note, open}. Anything else is a function that returns its own cards.
const SECTIONS = [
  ['protection', 'shield', 'Protection', [
    ['How Rook works', '', [choiceCard]],
    ['Checks', '', [
      ['danger', 'shieldX', 'Block known dangerous sites', 'Malware, fake download pages and scams'],
      ['bookmarks', 'bookmark', 'Check new bookmarks', 'Warns you when a bookmark contains code or leads to a dangerous site'],
      ['downloads', 'download', 'Ask before keeping programs', 'Shows where a program came from and who signed it'],
      ['extensions', 'puzzle', 'Check new extensions', 'Keeps a powerful extension off until you allow it'],
      ['optimizer', 'code', 'Reduce what attackers can target', 'Turns off script optimising. Games and other heavy sites can run several times slower', { on: 2, off: 1 }],
    ]],
  ]],
  ['accounts', 'user', 'Accounts', [
    ['Your accounts', 'Sign in on the site’s own page once, and Rook keeps you signed in. Rook never sees your password for these.', [accountsCard]],
    ['Staying signed in', '', [
      ['startup', 'window', 'When Rook opens', 'Continuing also keeps sign-ins that end when a browser closes', [[5, 'Show a new tab'], [1, 'Continue where I left off']]],
      ['clearCookies', 'leave', 'Sign out of every site when Rook closes', 'Then there are no sign-ins left on this PC to steal'],
      { icon: 'cookie', name: 'Sign-ins and data of every site', note: 'See and delete what each site has stored', open: 'chrome://settings/content/all' },
    ]],
  ]],
  ['logins', 'key', 'Passwords and autofill', [
    ['Passwords', 'Encrypted with a key that only your Windows account can open.', [
      ['passwords', 'key', 'Save and fill in passwords', 'Rook asks before it saves one'],
      ['autoSignIn', 'bolt', 'Sign in automatically', 'When a site supports it and you have one saved account there'],
      { icon: 'search', name: 'Saved passwords', note: 'Search, see, copy, add, change and delete them', open: 'chrome://password-manager/passwords' },
      { icon: 'files', name: 'Import or export passwords', note: 'From or to a file', open: 'chrome://password-manager/settings' },
    ]],
    ['', '', [generatorCard]],
    ['Autofill', '', [
      ['addresses', 'home', 'Save and fill in addresses', 'Names, emails, phone numbers and postal addresses'],
      { icon: 'user', name: 'Saved addresses', note: 'Add, change and delete them', open: 'chrome://settings/contactInfo' },
      ['cards', 'card', 'Save and fill in payment cards', 'Security codes are never saved'],
      { icon: 'card', name: 'Saved payment cards', note: 'Add, change and delete them', open: 'chrome://settings/payments' },
    ]],
    ['Protection from viruses that steal sign-ins', 'Rook keeps the key to your saved passwords and cookies away from where these viruses look, and stops other programs from reading its memory. A virus built for Rook, or one with administrator rights, could still get through.', [lockCard]],
  ]],
  ['default', 'star', 'Default browser', [
    ['Default browser', 'The browser that opens links from other programs.', [defaultCard]],
  ]],
  ['engines', 'search', 'Search', [
    ['Search', '', [
      ['search', 'search', 'Search engine', 'Used when you type words into the address bar', [['duckduckgo', 'DuckDuckGo'], ['brave', 'Brave Search'], ['startpage', 'Startpage'], ['mojeek', 'Mojeek'], ['qwant', 'Qwant'], ['ecosia', 'Ecosia'], ['google', 'Google'], ['bing', 'Bing']]],
      ['bangs', 'bolt', 'Search shortcuts', 'Type !w cats to search Wikipedia. The list comes from GitHub'],
      { icon: 'sliders', name: 'More search settings', note: 'Add your own search engines', open: 'chrome://settings/search' },
    ]],
  ]],
  ['ads', 'ban', 'Ads and pop-ups', [
    ['Pop-ups', '', [
      ['popupNotice', 'window', 'Tell me when a pop-up is blocked', 'You can then open it, or always allow pop-ups on that site'],
      ['popups', 'window', 'Pop-ups that open without a click', 'Blocked ones are listed in the address bar', ALLOW],
    ]],
    ['Ad blocker', 'Some sites refuse to work when they notice an ad blocker. Fresh lists are the best defence, so keep them updated.', [
      { icon: 'refresh', name: 'Update the block lists', note: 'Opens uBlock Origin, the ad blocker inside Rook', open: UBLOCK + '#3p-filters.html' },
      { icon: 'sliders', name: 'Ad blocker settings', note: 'Your own rules and trusted sites', open: UBLOCK + '#settings.html' },
    ]],
    ['Sites that may open pop-ups', '', [() => allowedCard(['allowedPopups'])]],
  ]],
  ['privacy', 'eyeOff', 'Privacy', [
    ['Tracking', '', [
      ['cookies', 'cookie', 'Block cookies from other sites', 'Stops most tracking from site to site', { on: 1, off: 0 }],
      ['noise', 'fingerprint', 'Make your browser harder to recognise', 'Adds small changes to the details sites use to identify you'],
      ['gpc', 'ban', 'Tell sites not to sell your data', 'Some places require sites to respect this'],
    ]],
    ['When Rook closes', '', [
      ['clearHistory', 'history', 'Clear history', 'Also clears the download list and saved page files'],
      { icon: 'trash', name: 'Clear browsing data now', note: 'History, cookies, cached files and more', open: 'chrome://settings/clearBrowserData' },
    ]],
  ]],
  ['connection', 'world', 'Connection', [
    ['Connection', '', [
      ['https', 'lock', 'Warn before opening insecure pages', 'Others on the network can read and change those pages'],
      ['dns', 'search', 'Look up site addresses with', 'The first two are encrypted and refuse known malware sites', [['quad9', 'Quad9'], ['cloudflare', 'Cloudflare (faster)'], ['system', 'Your internet provider']]],
      ['webrtc', 'camera', 'In video calls, show your', 'Hiding it can stop some calls from working', [['default_public_interface_only', 'Public address'], ['disable_non_proxied_udp', 'No address']]],
    ]],
    ['Downloads for Rook itself', 'Rook gets these straight from the source, with nobody in between.', [
      ['store', 'puzzle', 'Extensions and their updates', 'From Google’s Chrome Web Store. Off means no new extensions and no updates'],
      ['dictionaries', 'letters', 'Spelling dictionaries', 'From Google, when you add a language'],
    ]],
  ]],
  ['sites', 'sliders', 'Site permissions', [
    ['What sites may do', 'These apply to every site you haven’t made a choice for.', [
      ['location', 'pin', 'Know your location', '', BLOCK],
      ['camera', 'camera', 'Use your camera', '', BLOCK],
      ['microphone', 'mic', 'Use your microphone', '', BLOCK],
      ['notifications', 'bell', 'Send notifications', 'Scam sites often use these', BLOCK],
      ['clipboard', 'clipboard', 'Read what you copied', '', BLOCK],
      ['files', 'file', 'Change files you open', '', BLOCK],
      ['manyDownloads', 'files', 'Download several files at once', '', BLOCK],
      ['devices', 'bluetooth', 'Use USB, Bluetooth, serial and MIDI devices', '', BLOCK],
      ['localNetwork', 'router', 'Reach devices and programs on your network', '', BLOCK],
      ['sensors', 'phone', 'Read motion sensors', '', ALLOW],
      ['deviceDetails', 'letters', 'See your fonts, screens and when you’re away', '', BLOCK],
    ]],
    ['Streaming', 'Netflix, Disney+ and others only play in an engine that is exactly as its makers signed it. Rook keeps one for them, with sign-ins of its own.', [
      ['streaming', 'play', 'Open streaming sites in the streaming window', 'Downloaded the first time you need it'],
      streamCard,
    ]],
    ['', '', [{ icon: 'world', name: 'Choose for single sites', note: 'See and change what each site may do', open: 'chrome://settings/content/all' }]],
  ]],
  ['performance', 'bolt', 'Performance', [
    ['Performance', '', [
      ['memorySaver', 'moon', 'Put unused tabs to sleep', 'Frees memory. A sleeping tab reloads when you return to it', { on: 2, off: 0 }],
      { icon: 'sliders', name: 'More performance settings', note: 'Sites that should never sleep, and preloading', open: 'chrome://settings/performance' },
    ]],
  ]],
  ['allowed', 'checked', 'Always allowed', [
    ['Always allowed', 'Things you told Rook to stop asking about.', [heldCard, () => allowedCard(['allowedBookmarks', 'allowedExtensions', 'allowedSources', 'allowedPopups'])]],
    ['Bookmarks you already have', '', [bookmarkCard]],
  ]],
  ['about', 'info', 'About Rook', [
    ['About Rook', '', [aboutCard]],
    ['Updates', 'New versions come from GitHub. They close security holes, so install them soon.', [
      updateCard,
      ['updates', 'download', 'When there is an update', 'Rook looks once a day. An engine update is about 200 MB', [['auto', 'Download it and tell me'], ['ask', 'Tell me first'], ['off', 'Only look when I ask']]],
    ]],
  ]],
];
const BROWSER = [
  ['download', 'Import from a browser', 'import.html'],
  ['palette', 'Appearance', 'chrome://settings/appearance'],
  ['puzzle', 'Extensions', 'chrome://extensions'],
];
const LISTS = { allowedBookmarks: ['bookmark', 'Bookmark'], allowedExtensions: ['puzzle', 'Extension'], allowedSources: ['download', 'Programs from this site'], allowedPopups: ['window', 'Pop-ups on this site'] };

const say = text => { $('message').textContent = text; };
const go = url => chrome.tabs.create({ url });
let now = { values: {} }, changingLock = false, badBookmarks = null;

async function change(part) {
  try { await rook('/settings', part); } catch (e) { say(why(e)); }
  await refresh();
}

function text(name, note) {
  const t = make('span', name, { className: 'text' });
  if (note) t.append(make('small', note));
  return t;
}
const card = (...rows) => { const c = make('div', '', { className: 'card' }); c.append(...rows); return c; };
function line(ic, name, note, ...end) {
  const r = make('div', '', { className: 'row' });
  r.append(icon(ic), text(name, note), ...end);
  return r;
}

function control([id, , name, , options]) {
  const value = now.values[id];
  if (Array.isArray(options)) {
    const s = make('select', '', { id, ariaLabel: name, onchange: () => change({ [id]: options[s.selectedIndex]?.[0] }) });
    options.forEach(([, label]) => s.append(make('option', label)));
    s.selectedIndex = options.findIndex(o => o[0] === value);
    return s;
  }
  const { on = true, off = false } = options || {};
  const box = make('input', '', { id, type: 'checkbox', checked: value === on, onchange: e => change({ [id]: e.target.checked ? on : off }) });
  box.setAttribute('role', 'switch');
  return box;
}

function row(item) {
  if (item.open) {
    const b = make('button', '', { className: 'row', onclick: () => go(item.open) });
    b.append(icon(item.icon), text(item.name, item.note), icon('out'));
    return b;
  }
  const r = make(Array.isArray(item[4]) ? 'div' : 'label', '', { className: 'row' });
  r.append(icon(item[1]), text(item[2], item[3]), control(item));
  return r;
}

function choiceCard() {
  return card(...CHOICES.map(([id, ic, name, note]) => {
    const r = make('label', '', { className: 'row pick' + (now.choice === id ? ' on' : '') });
    r.append(make('input', '', { type: 'radio', name: 'choice', id: 'choice-' + id, value: id, checked: now.choice === id, onchange: async () => {
      try { await rook('/choose/' + id, true); } catch (e) { say(why(e)); }
      refresh();
    } }), icon(ic), text(name, note));
    return r;
  }));
}

function lockCard() {
  const c = card(line('lock', 'Password when Rook opens', now.locked ? 'On. Your sign-ins are unreadable while Rook is closed' : 'Makes your sign-ins unreadable while Rook is closed',
    make('button', changingLock ? 'Cancel' : now.locked ? 'Change' : 'Set a password', { id: 'lockOpen', onclick: () => { changingLock = !changingLock; draw(); (document.querySelector('.form input'))?.focus(); } })));
  if (!changingLock) return c;
  const form = make('form', '', { className: 'form' }), fields = {};
  for (const [id, hint] of [...(now.locked ? [['old', 'Current password']] : []), ['first', now.locked ? 'New password, or leave empty to turn this off' : 'Password'], ['again', 'Same password again']]) {
    const f = make('label', '', { className: 'field' });
    f.append(fields[id] = make('input', '', { type: 'password', id, placeholder: hint, ariaLabel: hint, autocomplete: id === 'old' ? 'current-password' : 'new-password' }));
    form.append(f);
  }
  const note = make('p', '', { className: 'warn', role: 'alert' });
  form.append(note, make('small', 'If you forget the password, you’ll have to sign in to your sites again, and passwords saved in Rook are lost.'), make('button', 'Save', { className: 'main', id: 'lockSave' }));
  form.onsubmit = async e => {
    e.preventDefault();
    const problem = now.locked && !fields.first.value && !fields.again.value ? '' : passwordProblem(fields.first.value, fields.again.value);
    if (problem) { note.textContent = problem; return; }
    try { await rook('/lock', { old: fields.old?.value || '', new: fields.first.value }); } catch (err) { note.textContent = why(err); return; }
    changingLock = false;
    refresh();
  };
  c.append(form);
  return c;
}

function defaultCard() {
  const on = now.default;
  const ask = make('button', on ? 'Open Windows settings' : 'Make Rook the default', { id: 'makeDefault', className: on ? '' : 'main', onclick: () => rook('/default', true).then(refresh, e => say(why(e))) });
  const rows = [line('star', on ? 'Rook is your default browser' : 'Rook isn’t your default browser', on ? '' : 'Windows opens its own settings. Choose Rook there under Web browser', ask)];
  if (now.listed) rows.push(line('leave', 'Take Rook off Windows’ list of browsers', 'You can add it again at any time', make('button', 'Remove', { id: 'unlist', onclick: () => rook('/default/off', true).then(refresh, e => say(why(e))) })));
  return card(...rows);
}

let accounts = null;
async function checkAccounts() {
  accounts = await Promise.all(ACCOUNTS.map(signedIn));
  draw();
}
function accountsCard() {
  return card(...ACCOUNTS.map((a, i) => {
    const on = accounts?.[i], r = make('div', '', { className: 'row' });
    const b = on ? make('button', 'Sign out', { onclick: async () => { await signOut(a); checkAccounts(); } }) : make('button', 'Sign in', { onclick: () => go(a[2]) });
    b.setAttribute('aria-label', `${b.textContent}: ${a[0]}`);
    r.append(make('span', a[0][0], { className: 'letter' + (on ? ' on' : '') }), text(a[0], accounts ? (on ? 'Signed in' : a[1]) : ''), b);
    return r;
  }));
}

const LETTERS = 'abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789', SIGNS = '!#$%&*+-=?@_';
let made = '', long = 20;
/** Every kind of character at least once, and no look-alikes such as l and 1. */
function newPassword() {
  const all = LETTERS + SIGNS, pick = () => { let n; do n = crypto.getRandomValues(new Uint8Array(1))[0]; while (n >= all.length * 3); return all[n % all.length]; };
  do made = Array.from({ length: long }, pick).join(''); while (![/[a-z]/, /[A-Z]/, /\d/, /[^a-z0-9]/i].every(t => t.test(made)));
}
function generatorCard() {
  if (!made) newPassword();
  const size = make('select', '', { id: 'size', ariaLabel: 'Length', onchange: () => { long = +size.value; newPassword(); draw(); } });
  for (const n of [12, 16, 20, 28, 40]) size.append(make('option', `${n} characters`, { value: n, selected: n === long }));
  const r = make('div', '', { className: 'row made' });
  r.append(make('code', made, { id: 'made' }), make('button', 'Another', { id: 'another', onclick: () => { newPassword(); draw(); } }),
    make('button', 'Copy', { id: 'copy', className: 'main', onclick: async e => { await navigator.clipboard.writeText(made); e.target.textContent = 'Copied'; } }));
  return card(line('dice', 'Make a strong password', 'Made on this PC and not stored until you save it on a site', size), r);
}

async function forget(list, key) {
  if (list === 'allowedExtensions') await chrome.management.setEnabled(key, false).catch(() => {});
  const all = await load(list, {});
  delete all[key];
  await save(list, all);
}

const stored = {};
function allowedCard(lists) {
  const rows = lists.flatMap(list => Object.entries(stored[list] || {}).map(([key, name]) =>
    line(LISTS[list][0], name, LISTS[list][1], make('button', list === 'allowedExtensions' ? 'Turn off' : 'Stop allowing', { onclick: () => forget(list, key) }))));
  return card(...(rows.length ? rows : [line('checked', 'Nothing yet', '')]));
}

function heldCard() {
  const n = (stored.held || []).length;
  if (!n) return '';
  return card(line('alert', `${n} waiting for your answer`, '', make('button', 'Review', { className: 'main', onclick: () => chrome.windows.create({ url: 'ask.html', type: 'popup', width: 520, height: 600 }) })));
}

async function checkBookmarks() {
  badBookmarks = 'checking';
  draw();
  try { badBookmarks = await findBadBookmarks(); } catch (e) { badBookmarks = null; say(why(e)); }
  draw();
}

function bookmarkCard() {
  const again = make('button', 'Check', { id: 'checkBookmarks', disabled: badBookmarks === 'checking', onclick: checkBookmarks });
  const found = Array.isArray(badBookmarks) ? badBookmarks : [];
  const gone = b => { badBookmarks = badBookmarks.filter(x => x !== b); draw(); };
  return card(
    line('bookmark', 'Look for code and dangerous sites', badBookmarks === 'checking' ? 'Checking' : Array.isArray(badBookmarks) ? (found.length ? `${found.length} to look at` : 'Nothing found') : '', again),
    ...found.map(b => line('alert', b.title || 'No name', b.site ? 'Leads to a known dangerous site' : ['Contains code', ...b.code.can].join('. '),
      make('button', 'Always allow', { onclick: async () => { await allow('allowedBookmarks', { key: await fingerprint(b.url), name: b.title || b.url.slice(0, 60) }); gone(b); } }),
      make('button', 'Remove', { className: 'main', onclick: async () => { await chrome.bookmarks.remove(b.id); gone(b); } }))));
}

function streamCard() {
  const s = now.about?.stream;
  if (!s?.ready) return '';
  return card(line('download', 'Streaming window', 'Downloaded. You can remove it, and your sign-ins there stay', make('button', 'Remove', { id: 'streamRemove', onclick: () => rook('/stream/remove', true).then(() => { say(''); refresh(); }, e => say(why(e))) })));
}

function aboutCard() {
  const s = now.about || {}, d = s.engineDays;
  return card(
    line('tower', 'Rook ' + (s.version || ''), 'Engine ' + (s.engine || '') + (d === undefined ? '' : d ? `, installed ${d} ${d === 1 ? 'day' : 'days'} ago` : ', installed today')),
    row({ icon: 'code', name: 'Source code', note: 'Rook is free software. Read how it works, or report a problem', open: s.source }),
    row({ icon: 'file', name: 'Licences', note: 'The open-source work Rook is built on', open: 'chrome://credits' }));
}

function updateCard() {
  const s = now.about || {}, busy = updateBusy(s.update), news = busy ? null : updateNews(s.update);
  const old = s.engineDays >= 21 ? 'The engine is over three weeks old. Check for security updates' : 'Rook ' + (s.version || '');
  const act = news ? news.act : () => rook('/update', true);
  return card(line('refresh', news ? news.title : 'Updates', busy || news?.note || s.update?.note || old,
    make('button', news ? news.button : 'Check for updates', { id: 'update', className: news ? 'main' : '', disabled: !!busy, onclick: () => act().then(refresh, e => say(why(e))) })));
}

/** One section, or everything that matches the search. */
function draw() {
  const words = $('find').value.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const open = SECTIONS.find(s => s[0] === location.hash.slice(1)) || SECTIONS[0];
  const focus = document.activeElement?.id, out = [];
  for (const [id, , title, groups] of words.length ? SECTIONS : [open]) {
    for (const [head, note, items] of groups) {
      const fits = i => words.every(w => `${title} ${head} ${typeof i === 'function' ? note : i.name || i[2] + ' ' + i[3]} ${i.note || ''}`.toLowerCase().includes(w));
      const kept = items.filter(i => !words.length || fits(i));
      if (!kept.length) continue;
      const s = make('section'), plain = kept.filter(i => typeof i !== 'function');
      if (head) s.append(make('h2', words.length && head !== title ? `${title}: ${head}` : head));
      if (note && !words.length) s.append(make('p', note));
      s.append(...kept.filter(i => typeof i === 'function').map(f => f()), plain.length ? card(...plain.map(row)) : '');
      out.push(s);
    }
    if (id === 'protection' && !words.length && now.scanner === false) out.unshift(noScanner());
  }
  $('page').replaceChildren(...(out.length ? out : [make('p', 'Nothing matches that.')]));
  for (const b of $('menu').children) {
    if (!words.length && b.dataset.id === open[0]) b.setAttribute('aria-current', 'page');
    else b.removeAttribute('aria-current');
  }
  if (focus && focus !== 'find') $(focus)?.focus();
}

function noScanner() {
  const n = make('div', '', { className: 'note', id: 'scanner' });
  n.append(icon('alert'), make('span', 'This PC has no virus scanner. Rook can stop known bad downloads, but it can’t find or remove a virus that is already on the PC.'));
  return n;
}

async function refresh() {
  try {
    const [s, about] = await Promise.all([rook('/settings'), rook('/state')]);
    now = { ...s, about };
    $('restart').hidden = !s.restart;
  } catch (e) { say(why(e)); }
  draw();
  if (updateBusy(now.about?.update)) setTimeout(refresh, 1000);
}

async function readLists() {
  Object.assign(stored, await chrome.storage.local.get({ held: [], ...Object.fromEntries(Object.keys(LISTS).map(k => [k, {}])) }));
  draw();
}

drawIcons();
for (const [id, ic, name] of SECTIONS) {
  const b = make('button', '', { onclick: () => { $('find').value = ''; location.hash = id; scrollTo(0, 0); draw(); } });
  b.dataset.id = id;
  b.append(icon(ic), make('span', name));
  $('menu').append(b);
}
for (const [ic, name, url] of BROWSER) {
  const b = make('button', '', { onclick: () => go(url) });
  b.append(icon(ic), make('span', name), icon('out', 'out'));
  $('browserMenu').append(b);
}
$('find').oninput = draw;
$('restartNow').onclick = () => restartRook().catch(e => say(why(e)));
addEventListener('hashchange', draw);
chrome.storage.onChanged.addListener(readLists);
if (location.hash === '#bookmarks') { location.replace('#allowed'); checkBookmarks(); }
chrome.cookies.onChanged.addListener(() => { clearTimeout(checkAccounts.soon); checkAccounts.soon = setTimeout(checkAccounts, 400); });
refresh();
readLists();
checkAccounts();
