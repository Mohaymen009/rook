// Sends a page to the streaming window, and sets that window up the first time.
const url = decodeURIComponent(location.hash.slice(1)).replace(/^http:/, 'https:'), name = streamingSite(url) || siteOf(url);
let opened = false, asked = false;

function look(title, text, { act = '', run = null, part = null, wait = false } = {}) {
  $('title').textContent = title;
  $('text').textContent = text;
  $('act').textContent = act;
  $('act').hidden = !act;
  $('act').onclick = run;
  $('part').hidden = part === null;
  if (part !== null) {
    $('part').firstElementChild.style.width = part + '%';
    $('part').setAttribute('aria-valuenow', part);
  }
  $('wait').hidden = !wait;
}

async function open() {
  opened = true;
  $('message').textContent = '';
  try { await rook('/stream/open', { url }); } catch (e) { $('message').textContent = why(e); }
  look(`${name} opens in the streaming window`, 'You sign in there once, separately from Rook. The first time, it also asks to install Google\u2019s video component. Choose Allow, then press F5.', { act: 'Open it again', run: open });
}

async function get() {
  asked = true;
  $('message').textContent = '';
  try { await rook('/stream/get', true); } catch (e) { $('message').textContent = why(e); }
  show();
}

async function show() {
  let s;
  try { s = (await rook('/state')).stream; } catch (e) { $('message').textContent = why(e); return; }
  if (s.ready && !s.busy) return opened || open();
  if (s.busy) {
    const mb = n => Math.round(n / 1048576), loading = s.size && s.got < s.size;
    look('Getting the streaming window ready', loading ? `${mb(s.got)} of ${mb(s.size)} MB` : s.size ? 'Checking and unpacking. This takes about a minute.' : 'Looking for the download',
      loading ? { part: Math.round(s.got / s.size * 100) } : { wait: true });
    return setTimeout(show, 600);
  }
  look(`${name} needs the streaming window`, 'Netflix, Disney+ and others only play in an engine that is exactly as its makers signed it. Rook can download one from Helium. It is about 200 MB, and only has to be done once.', { act: asked ? 'Try again' : 'Download and open', run: get });
  if (s.note) $('message').textContent = s.note;
}

$('badge').append(icon('play'));
$('here').hidden = !streamingSite(url);
$('here').onclick = async () => {
  const { here = [] } = await chrome.storage.session.get('here');
  await chrome.storage.session.set({ here: [...here, siteOf(url)] });
  location.replace(url);
};
drawBars($('bars'));
if (/^https:/.test(url)) show();
else look('Only for secure sites', 'The streaming window opens addresses that start with https.');
