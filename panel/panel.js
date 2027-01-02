const allowed = new Set();
const say = text => { $('message').textContent = text; };

document.querySelectorAll('[data-open]').forEach(b => b.onclick = () => rook('/open/' + b.dataset.open, true).then(() => close(), e => say(why(e))));
$('update').onclick = () => rook('/update', true).then(show, e => say(why(e)));
const MODES = { speed: 'Speed', privacy: 'Maximum privacy and security', security: 'Security' };

/** Pop-ups the ad blocker closed on the page you are looking at. */
async function showPopups() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  const mine = ((await chrome.storage.session.get('popups')).popups || []).filter(p => p.tab === tab?.id && p.site === siteOf(tab.url));
  $('popups').hidden = !mine.length;
  $('popups').replaceChildren(...mine.slice(-3).reverse().map(p => {
    const d = make('div', '', { className: 'popup' }), b = make('div', '', { className: 'buttons' });
    const done = async (act, url) => {
      // First, because this panel closes as soon as another tab opens.
      await chrome.runtime.sendMessage({ forgetPopups: p.tab, url });
      await act();
      close();
    };
    b.append(
      make('button', 'Open it', { className: 'main', onclick: () => done(() => chrome.tabs.create({ url: p.url, index: tab.index + 1 }), p.url) }),
      make('button', 'Always allow on this site', { onclick: () => done(async () => { await allow('allowedPopups', { key: p.site, name: p.site }); await chrome.tabs.create({ url: p.url, index: tab.index + 1 }); }) }));
    d.append(make('b', 'Pop-up blocked'), make('p', p.url.replace(/^https?:\/\/(www\.)?/, ''), { title: p.url }), b);
    return d;
  }));
}

/** For pages with protected video. Rook can't see which pages have that, so it offers it on every site. */
chrome.tabs.query({ active: true, currentWindow: true }).then(([tab]) => {
  $('stream').hidden = !/^https:/.test(tab?.url || '');
  $('stream').onclick = () => chrome.tabs.create({ url: chrome.runtime.getURL('stream.html#') + encodeURIComponent(tab.url), index: tab.index + 1 }).then(() => close());
});

$('settings').onclick = () => chrome.runtime.openOptionsPage(() => close());

function line([host, times]) {
  const li = make('li'), name = make('span', host, { title: host }), n = make('i', times), b = make('button', allowed.has(host) ? 'Allowed' : 'Allow', { disabled: allowed.has(host) });
  b.setAttribute('aria-label', 'Allow ' + host);
  b.onclick = () => rook('/allow/' + host, true).then(() => {
    allowed.add(host);
    b.textContent = 'Allowed';
    b.disabled = true;
    say('Takes effect the next time you open Rook.');
  }, e => say(why(e)));
  li.append(name, n, b);
  return li;
}

/** An update you can install or download. */
function showNews(news) {
  $('news').hidden = !news;
  if (!news) return $('news').replaceChildren();
  const d = make('div', '', { className: 'popup' }), b = make('div', '', { className: 'buttons' });
  b.append(make('button', news.button, { className: 'main', onclick: () => news.act().then(show, e => say(why(e))) }),
    make('button', 'What\u2019s new', { onclick: () => chrome.tabs.create({ url: source + '/releases' }).then(() => close()) }));
  d.append(make('b', news.title), make('p', news.note), b);
  $('news').replaceChildren(d);
}

let source;
async function show() {
  let s;
  try { s = await rook('/state'); } catch (e) { return say(why(e)); }
  source = s.source;
  $('list').replaceChildren(...s.blocked.slice(0, 50).map(line));
  $('count').textContent = s.blocked.reduce((n, [, times]) => n + times, 0).toLocaleString();
  $('list').hidden = !s.blocked.length;
  $('mode').textContent = MODES[s.choice] || 'Your own settings';
  const d = s.engineDays;
  $('engine').textContent = 'Engine ' + s.engine;
  const busy = updateBusy(s.update), news = busy ? null : updateNews(s.update);
  $('update').disabled = !!busy;
  $('update').hidden = !!news;
  $('update').textContent = busy || 'Check for updates';
  showNews(news);
  if (s.update.note) say(s.update.note);
  else if (d >= 21 && !news && !allowed.size) say('The engine is over three weeks old. Check for security updates.');
  if (busy) setTimeout(show, 1000);
}
drawIcons();
$('top').prepend(icon('tower', 'tower'));
show();
showPopups();
