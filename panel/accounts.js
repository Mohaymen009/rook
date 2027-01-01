// The accounts you are signed in to. Rook sees that from a cookie each of these sites only sets for people
// who are signed in. Signing in always happens on the site's own page.

/** [name, what it covers, where to sign in, its sites, the cookie that shows you are signed in] */
const ACCOUNTS = [
  ['Google', 'YouTube, Gmail, Drive, Maps and every site with a Google button', 'https://accounts.google.com/', ['google.com', 'youtube.com'], 'SID'],
  ['Microsoft', 'Outlook, OneDrive, Office and Xbox', 'https://login.live.com/', ['live.com', 'microsoftonline.com', 'microsoft.com'], 'MSPAuth'],
  ['Apple', 'iCloud and sites with an Apple button', 'https://account.apple.com/sign-in', ['apple.com', 'icloud.com'], 'myacinfo'],
  ['GitHub', '', 'https://github.com/login', ['github.com'], 'user_session'],
  ['Facebook', 'Also Messenger and sites with a Facebook button', 'https://www.facebook.com/login', ['facebook.com', 'messenger.com'], 'c_user'],
  ['Instagram', '', 'https://www.instagram.com/accounts/login/', ['instagram.com'], 'sessionid'],
  ['X', '', 'https://x.com/login', ['x.com', 'twitter.com'], 'auth_token'],
  ['Reddit', '', 'https://www.reddit.com/login/', ['reddit.com'], 'reddit_session'],
  ['Amazon', '', 'https://www.amazon.com/gp/css/homepage.html', ['amazon.com'], 'at-main'],
  ['LinkedIn', '', 'https://www.linkedin.com/login', ['linkedin.com'], 'li_at'],
  ['Spotify', '', 'https://accounts.spotify.com/login', ['spotify.com'], 'sp_dc'],
  ['Twitch', '', 'https://www.twitch.tv/login', ['twitch.tv'], 'auth-token'],
];

async function signedIn([, , , sites, name]) {
  for (const domain of sites) if ((await chrome.cookies.getAll({ domain, name })).some(c => c.value)) return true;
  return false;
}

/** Removes the cookies of one account's sites, and nothing else. */
async function signOut([, , , sites]) {
  for (const domain of sites) {
    for (const c of await chrome.cookies.getAll({ domain, partitionKey: {} })) {
      await chrome.cookies.remove({ url: `http${c.secure ? 's' : ''}://${c.domain.replace(/^\./, '')}${c.path}`, name: c.name, storeId: c.storeId, partitionKey: c.partitionKey });
    }
  }
}
