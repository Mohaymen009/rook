// Shared by every Rook page and the background guard.
let address;

/** Asks the Rook program. With a body, or `true`, it changes something. */
async function rook(path, body) {
  address ??= (await (await fetch(chrome.runtime.getURL('address.json'))).json()).at;
  const change = body !== undefined;
  const r = await fetch(address + path, change ? { method: 'POST', body: body === true ? '' : JSON.stringify(body) } : {});
  const text = await r.text();
  if (!r.ok) throw new Error(text || 'Rook didn\u2019t accept that.');
  return text ? JSON.parse(text) : null;
}

/** Restarts the browser. Rook remembers your tabs until it is open again. With another path it also installs an update. */
async function restartRook(path = '/restart') {
  const all = await chrome.windows.getAll({ populate: true, windowTypes: ['normal'] });
  const can = url => /^(https?|chrome|chrome-extension|file):/.test(url) && url.length < 8000;
  // A tab that is still loading only has a pending address.
  await rook(path, { windows: all.map(w => w.tabs.map(t => t.pendingUrl || t.url || '').filter(can)).filter(w => w.length) });
}

/** What the update is called, what it says about itself, and what its button does. Nothing when there is nothing to do. */
function updateNews(u) {
  const name = u?.rook ? 'Rook ' + u.version : 'Engine ' + u?.version, mb = n => Math.round(n / 1e6) || 1;
  if (u?.step === 'ready') return { title: name + ' is ready', note: 'Restart to finish the update. Your tabs come back by themselves.', button: 'Restart now', act: () => restartRook('/update/install') };
  if (u?.step === 'found') return { title: name + ' is out', note: (u.rook ? 'A new version of Rook' : 'Security fixes for the part that shows websites') + `. ${mb(u.size)} MB to download.`, button: 'Download', act: () => rook('/update', true) };
  return null;
}
const updateBusy = u => (u?.step === 'looking' ? 'Looking for updates' : u?.step === 'getting' ? (u.size && u.got < u.size ? `Downloading, ${Math.floor(u.got / u.size * 100)}%` : 'Getting the update ready') : '');

const LOST = 'Rook isn\u2019t responding. Close every window and open Rook again.';
const why = e => (e instanceof TypeError ? LOST : e.message);

/** Why each of these hosts is blocked: "danger", "tracker", or not listed. */
async function blockedHosts(hosts) {
  const out = {};
  for (let i = 0; i < hosts.length; i += 1000) Object.assign(out, await rook('/sites', { hosts: hosts.slice(i, i + 1000) }));
  return out;
}

function hostOf(url) {
  try { return new URL(url).hostname; } catch { return ''; }
}

// Sites that only play in the streaming window.
const STREAMING = {
  'netflix.com': 'Netflix', 'disneyplus.com': 'Disney+', 'primevideo.com': 'Prime Video', 'max.com': 'HBO Max', 'hbomax.com': 'HBO Max', 'tv.apple.com': 'Apple TV',
  'hulu.com': 'Hulu', 'paramountplus.com': 'Paramount+', 'peacocktv.com': 'Peacock', 'discoveryplus.com': 'discovery+', 'crunchyroll.com': 'Crunchyroll', 'dazn.com': 'DAZN',
  'osnplus.com': 'OSN+', 'shahid.mbc.net': 'Shahid', 'starzplay.com': 'STARZPLAY', 'open.spotify.com': 'Spotify', 'tidal.com': 'TIDAL', 'nowtv.com': 'NOW', 'mubi.com': 'MUBI',
};
const streamingSite = url => { const h = hostOf(url), k = /^https?:/.test(url) && Object.keys(STREAMING).find(s => h === s || h.endsWith('.' + s)); return k ? STREAMING[k] : ''; };

/** The name a site is allowed under. */
const siteOf = url => hostOf(url).replace(/^www\./, '');

async function fingerprint(text) {
  const d = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(text));
  return [...new Uint8Array(d)].map(b => b.toString(16).padStart(2, '0')).join('');
}

/** Things waiting for an answer, and things you chose to always allow. */
const load = async (key, empty) => (await chrome.storage.local.get(key))[key] ?? empty;
const save = (key, value) => chrome.storage.local.set({ [key]: value });

async function allow(list, entry) {
  const now = await load(list, {});
  now[entry.key] = entry.name;
  await save(list, now);
}

/** Finds code and dangerous sites among the bookmarks you already have. */
async function findBadBookmarks() {
  const all = [], walk = n => { if (n.url) all.push(n); n.children?.forEach(walk); };
  (await chrome.bookmarks.getTree()).forEach(walk);
  const ok = await load('allowedBookmarks', {});
  const hosts = await blockedHosts([...new Set(all.map(n => hostOf(n.url)).filter(Boolean))]);
  const bad = [];
  for (const n of all) {
    const code = scanBookmark(n.url), site = hosts[hostOf(n.url)] === 'danger';
    if ((code || site) && !ok[await fingerprint(n.url)]) bad.push({ id: n.id, title: n.title, url: n.url, code, site });
  }
  return bad;
}

/** What is wrong with a new password, or an empty text. */
function passwordProblem(first, again) {
  if (first.length < 8) return 'Use at least 8 characters.';
  return first === again ? '' : 'The two passwords are different.';
}

// What an extension may do, in plain words.
const EVERY_SITE = /^(<all_urls>|(\*|https?):\/\/\*\/.*)$/;
const ALL_SITES = 'Read and change everything on every site, including passwords';
const POWERS = {
  debugger: 'Take full control of your tabs',
  nativeMessaging: 'Talk to other programs on this PC',
  proxy: 'Send your internet traffic somewhere else',
  cookies: 'Read the cookies that keep you signed in',
  management: 'Turn off or remove other extensions',
  history: 'Read your browsing history',
  clipboardRead: 'Read what you copy',
  desktopCapture: 'Record your screen',
  privacy: 'Change your privacy settings',
  contentSettings: 'Change what sites are allowed to do',
};
const extensionCan = may => [...(may.some(m => EVERY_SITE.test(m)) ? [ALL_SITES] : []), ...Object.keys(POWERS).filter(p => may.includes(p)).map(p => POWERS[p])];

const $ = id => document.getElementById(id);

function make(tag, text, set = {}) {
  const e = Object.assign(document.createElement(tag), set);
  if (text) e.textContent = text;
  return e;
}
