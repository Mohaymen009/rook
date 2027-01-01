const url = decodeURIComponent(location.hash.slice(1)), host = hostOf(url);
(async () => {
  const reason = (await blockedHosts([host]).catch(() => ({ [host]: 'tracker' })))[host];
  // Allowed since this page was first shown.
  if (!reason && /^https?:/.test(url)) return location.replace(url);
  const danger = reason === 'danger';
  $('title').textContent = danger ? 'This site is dangerous' : 'Rook blocked this address';
  $('badge').className = danger ? 'badge warn' : 'badge';
  $('badge').replaceChildren(icon(danger ? 'shieldX' : 'eyeOff'));
  $('text').textContent = danger
    ? `${host} is on a list of sites that spread malware or scams, so Rook didn\u2019t load it. If you open it anyway, Rook will stop blocking it and restart. Your tabs will come back.`
    : `${host} is mostly used for tracking. If you need it, Rook will stop blocking it and restart. Your tabs will come back.`;
})();
drawIcons();
drawBars($('bars'));
$('back').onclick = () => (history.length > 2 ? history.go(-2) : chrome.tabs.getCurrent(t => chrome.tabs.update(t.id, { url: 'chrome://newtab' })));
$('open').onclick = async () => {
  try { await rook('/allow/' + host, true); await restartRook(); } catch (e) { $('message').textContent = why(e); }
};
