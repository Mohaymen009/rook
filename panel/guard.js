// Runs in the background. Wakes only when you add a bookmark, an extension or a download, when a page is blocked,
// and every half hour to see whether an update is ready.
importScripts('common.js', 'scan.js');

const UBLOCK = 'blockjmkbacgjkknlgpkjjiijinjdanf';

/** If Rook can't be asked, the check stays on. */
const on = id => rook('/state').then(s => s.on[id], () => true);

let queue = Promise.resolve();
/** One at a time, so two events can't overwrite each other's entry. */
const inTurn = job => (queue = queue.then(job, job));

async function ask(item) {
  await inTurn(async () => save('held', [...(await load('held', [])).filter(h => h.key !== item.key), item]));
  const url = chrome.runtime.getURL('ask.html');
  const open = await chrome.tabs.query({ url });
  if (open[0]) return chrome.windows.update(open[0].windowId, { focused: true });
  await chrome.windows.create({ url, type: 'popup', width: 520, height: 600, focused: true });
}

// The first question

/** The page can't be opened from outside, because the browser shows its first tab before Rook has loaded. */
const greet = () => inTurn(async () => {
  const url = chrome.runtime.getURL('setup.html');
  if ((await rook('/settings').catch(() => ({ chosen: 'unknown' }))).chosen || (await chrome.tabs.query({ url })).length) return;
  const [tab] = await chrome.tabs.query({ active: true, lastFocusedWindow: true });
  if (tab && isEmpty(urlOf(tab))) await chrome.tabs.update(tab.id, { url });
  else await chrome.tabs.create({ url });
});

const isEmpty = url => /^(chrome:\/\/newtab|about:blank|$)/.test(url || '');
const urlOf = tab => tab.pendingUrl || tab.url || '';

/**
 * Brings back tabs after a restart. If the history was cleared, the browser no longer knows any of them. Otherwise it
 * brings them back itself, except for those opened in the last seconds, because it saves its list only now and then.
 */
const reopen = () => inTurn(async () => {
  const windows = await rook('/reopen', true).catch(() => []);
  if (!windows.length) return;
  const wanted = windows.flat().filter(u => !isEmpty(u));
  let tabs = await chrome.tabs.query({});
  if (tabs.some(t => !isEmpty(urlOf(t)))) {
    await new Promise(r => setTimeout(r, 1500));
    tabs = await chrome.tabs.query({});
    const here = tabs.map(urlOf).filter(u => !isEmpty(u)), lost = wanted.length - here.length;
    // Counted too, because a tab can have moved on to another address by now.
    if (lost > 0) for (const url of wanted.filter(u => !here.includes(u)).slice(-lost)) await chrome.tabs.create({ url });
    return;
  }
  if (!wanted.length) return;
  const empty = tabs.filter(t => isEmpty(urlOf(t)));
  for (const url of windows) await chrome.windows.create({ url });
  await chrome.tabs.remove(empty.map(t => t.id));
});

// The engine's own page would make the engine the default, without Rook around it.
chrome.tabs.onUpdated.addListener((id, change) => {
  if (change.url?.startsWith('chrome://settings/defaultBrowser')) chrome.tabs.update(id, { url: chrome.runtime.getURL('settings.html#default') }).catch(() => {});
});

/** What came over from another browser, once, after the restart that did it. */
const showImport = () => inTurn(async () => {
  const r = await rook('/import/result', true).catch(() => null);
  if (r?.done) await chrome.tabs.create({ url: chrome.runtime.getURL('import.html#done') });
});

const begin = () => { greet(); reopen(); showImport(); checkOpenTabs(); };
chrome.runtime.onInstalled.addListener(begin);
chrome.runtime.onStartup.addListener(begin);

// Bookmarks

async function checkBookmark(node) {
  if (!node?.url || (await chrome.storage.session.get('importing')).importing || !(await on('bookmarks'))) return;
  const code = scanBookmark(node.url);
  const site = !code && hostOf(node.url) && (await blockedHosts([hostOf(node.url)]).catch(() => ({})))[hostOf(node.url)] === 'danger';
  if (!code && !site) return;
  const key = await fingerprint(node.url);
  if ((await load('allowedBookmarks', {}))[key]) return;
  // Taken out until you answer, so it can't be clicked by accident.
  await chrome.bookmarks.remove(node.id).catch(() => {});
  await ask({ kind: 'bookmark', key, title: node.title, url: node.url, parentId: node.parentId, index: node.index, code, site: site ? hostOf(node.url) : '' });
}
chrome.bookmarks.onCreated.addListener((id, node) => checkBookmark(node));
chrome.bookmarks.onChanged.addListener(async id => checkBookmark((await chrome.bookmarks.get(id).catch(() => []))[0]));
chrome.bookmarks.onImportBegan.addListener(() => chrome.storage.session.set({ importing: true }));
chrome.bookmarks.onImportEnded.addListener(async () => {
  await chrome.storage.session.set({ importing: false });
  if ((await on('bookmarks')) && (await findBadBookmarks()).length) chrome.tabs.create({ url: 'settings.html#bookmarks' });
});

// Extensions

async function extensionPowers(e) {
  const known = Object.keys(POWERS).filter(p => e.permissions.includes(p)).map(p => POWERS[p]);
  // Scripts that run on every page aren't listed as a permission. Only the browser's own warning mentions them.
  const warnings = await chrome.management.getPermissionWarningsById(e.id).catch(() => []);
  if (e.hostPermissions.some(h => EVERY_SITE.test(h)) || warnings.some(w => /all (your data on all )?websites|websites you visit/i.test(w))) {
    return [ALL_SITES, ...known];
  }
  // In other languages the warning can't be recognised, so it is shown as it is.
  return known.length || chrome.i18n.getUILanguage().startsWith('en') ? known : warnings;
}

const trust = e => inTurn(() => allow('allowedExtensions', { key: e.id, name: e.name }));

chrome.management.onInstalled.addListener(async e => {
  if (e.id === chrome.runtime.id || e.id === UBLOCK || e.type === 'theme' || (await load('allowedExtensions', {}))[e.id]) return;
  const can = await extensionPowers(e);
  if (!can.length || !(await on('extensions'))) return trust(e);
  await chrome.management.setEnabled(e.id, false).catch(() => {});
  await ask({ kind: 'extension', key: e.id, title: e.name, can });
});
chrome.management.onUninstalled.addListener(id => inTurn(async () => {
  const ok = await load('allowedExtensions', {});
  delete ok[id];
  await save('allowedExtensions', ok);
  await save('held', (await load('held', [])).filter(h => h.key !== id));
}));

// Anything installed before Rook started checking is left alone.
chrome.runtime.onInstalled.addListener(async ({ reason }) => {
  if (reason !== 'install') return;
  for (const e of await chrome.management.getAll()) if (![chrome.runtime.id, UBLOCK].includes(e.id) && e.type !== 'theme') await trust(e);
});

// Downloads

const PROGRAM = /\.(exe|msi|msix|msixbundle|appx|appxbundle|appinstaller|scr|com|pif|cpl|dll|bat|cmd|ps1|psm1|vbs|vbe|js|jse|wsf|wsh|hta|lnk|url|reg|jar|iso|img|vhd|vhdx|chm|msc|xll|docm|xlsm|pptm|application|appref-ms)$/i;
const DISGUISED = /\.(pdf|docx?|xlsx?|pptx?|jpe?g|png|gif|mp[34]|txt|zip|rar)[\s._-]*\.[a-z0-9]{2,11}$|\u202e/i;

let downloads = Promise.resolve();
const checkDownload = id => (downloads = downloads.then(() => inspectDownload(id)).catch(() => {}));

async function inspectDownload(id) {
  const [d] = await chrome.downloads.search({ id });
  if (!d?.filename) return;
  const key = 'download-' + id, seen = await chrome.storage.session.get(key);
  const name = d.filename.split(/[\\/]/).pop(), from = hostOf(d.finalUrl || d.url) || hostOf(d.referrer);
  const urls = [d.url, d.finalUrl, d.referrer].filter(Boolean);
  if (!seen[key]) {
    await chrome.storage.session.set({ [key]: 'started' });
    const { danger } = await rook('/inspect', { urls }).catch(() => ({}));
    if (danger) {
      await chrome.storage.session.set({ [key]: 'done' });
      await chrome.downloads.cancel(id).catch(() => {});
      await chrome.downloads.removeFile(id).catch(() => {});
      return ask({ kind: 'malware', key, title: name, from });
    }
  }
  if ((await chrome.downloads.search({ id }))[0]?.state !== 'complete' || (await chrome.storage.session.get(key))[key] === 'done') return;
  await chrome.storage.session.set({ [key]: 'done' });
  if (!PROGRAM.test(name) || !(await on('downloads')) || (await load('allowedSources', {}))[from]) return;
  const { checked, signer } = await rook('/inspect', { urls: [], file: d.filename }).catch(() => ({}));
  await ask({ kind: 'download', key, id, title: name, from, checked, signer, disguised: DISGUISED.test(name) });
}
chrome.downloads.onCreated.addListener(d => checkDownload(d.id));
chrome.downloads.onChanged.addListener(c => { if (c.filename || c.state?.current === 'complete') checkDownload(c.id); });

// Blocked pages

async function explain(tabId, url) {
  const host = hostOf(url);
  if (!host || !/^https?:/.test(url)) return;
  const again = () => new Promise(r => setTimeout(r, 700)).then(() => blockedHosts([host]));
  const reason = (await blockedHosts([host]).catch(again).catch(() => ({})))[host];
  if (reason) chrome.tabs.update(tabId, { url: chrome.runtime.getURL('stopped.html#') + encodeURIComponent(url) }).catch(() => {});
}
chrome.webNavigation.onErrorOccurred.addListener(d => { if (d.frameId === 0) explain(d.tabId, d.url); });
/** For pages that failed before this was running. A blocked site never loads, so its tab can only show an error. */
const checkOpenTabs = async () => { for (const t of await chrome.tabs.query({})) explain(t.id, t.url || ''); };

// Streaming

chrome.webNavigation.onBeforeNavigate.addListener(async d => {
  if (d.frameId !== 0 || !streamingSite(d.url)) return;
  const { here = [] } = await chrome.storage.session.get('here');
  if (here.includes(siteOf(d.url)) || !(await on('streaming'))) return;
  chrome.tabs.update(d.tabId, { url: chrome.runtime.getURL('stream.html#') + encodeURIComponent(d.url) }).catch(() => {});
});

// Updates. The Rook program looks for them. This only passes the message on.

async function tellUpdate() {
  const u = (await rook('/state').catch(() => null))?.update, news = updateNews(u), what = news && u.step + u.version;
  await chrome.action.setBadgeText({ text: news ? '1' : '' });
  await chrome.action.setTitle({ title: news ? news.title : 'Rook' });
  const told = !news || (await load('toldUpdate', '')) === what;
  // The panel opens by itself once, in a moment when you aren't typing, watching or listening to anything.
  if (!told && (await chrome.idle.queryState(20)) === 'idle') {
    const win = await chrome.windows.getLastFocused({ populate: true, windowTypes: ['normal'] }).catch(() => null);
    if (win?.focused && win.state !== 'fullscreen' && !win.tabs.some(t => t.audible)) {
      await chrome.action.openPopup({ windowId: win.id }).then(() => save('toldUpdate', what), () => {});
    }
  }
  chrome.alarms.create('update', { periodInMinutes: news && !told ? 2 : 30 });
}
chrome.alarms.onAlarm.addListener(tellUpdate);
chrome.runtime.onInstalled.addListener(tellUpdate);
chrome.runtime.onStartup.addListener(tellUpdate);

// Pop-ups

/** Tabs that a page opened a moment ago. The ad blocker closes the bad ones before they load. */
const opened = new Map();
chrome.webNavigation.onCreatedNavigationTarget.addListener(d => {
  opened.set(d.tabId, { from: d.sourceTabId, url: d.url });
  setTimeout(() => opened.delete(d.tabId), 5000);
});
chrome.webNavigation.onBeforeNavigate.addListener(d => {
  const p = opened.get(d.tabId);
  if (p && d.frameId === 0 && /^https?:/.test(d.url)) p.url = d.url;
});
chrome.webNavigation.onDOMContentLoaded.addListener(d => { if (d.frameId === 0) opened.delete(d.tabId); });
chrome.tabs.onRemoved.addListener(id => {
  const p = opened.get(id);
  opened.delete(id);
  if (p && /^https?:/.test(p.url)) inTurn(() => popupBlocked(p)).catch(() => {});
});

async function popupBlocked({ from, url }) {
  const tab = await chrome.tabs.get(from), site = siteOf(tab.url);
  if (!site) return;
  // Opened by Rook and not by the page, so the ad blocker leaves it alone.
  if ((await load('allowedPopups', {}))[site]) return chrome.tabs.create({ url, index: tab.index + 1, windowId: tab.windowId });
  const { popups = [], told = [] } = await chrome.storage.session.get(['popups', 'told']);
  const all = [...popups.filter(p => p.tab !== from || (p.site === site && p.url !== url)), { tab: from, site, url }].slice(-30);
  await chrome.storage.session.set({ popups: all });
  await chrome.action.setBadgeText({ tabId: from, text: String(all.filter(p => p.tab === from).length) });
  // The panel opens by itself once per site. After that the number on the icon is enough.
  if (told.includes(site) || !tab.active || !(await on('popupNotice'))) return;
  await chrome.storage.session.set({ told: [...told, site] });
  await chrome.action.openPopup({ windowId: tab.windowId }).catch(() => {});
}
chrome.runtime.onMessage.addListener(({ forgetPopups: tab, url }, sender, reply) => {
  if (!tab) return;
  inTurn(async () => {
    const popups = ((await chrome.storage.session.get('popups')).popups || []).filter(p => p.tab !== tab || (url && p.url !== url));
    await chrome.storage.session.set({ popups });
    await chrome.action.setBadgeText({ tabId: tab, text: String(popups.filter(p => p.tab === tab).length || '') });
  }).finally(() => reply());
  return true;
});
chrome.action.setBadgeBackgroundColor({ color: '#3450d1' });
chrome.action.setBadgeTextColor({ color: '#ffffff' });
