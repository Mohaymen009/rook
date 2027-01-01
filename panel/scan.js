// Reads a bookmark's code without running it and says what it is able to do.

/** Undoes the usual ways of hiding text: percent signs, \x41 and \u0041 codes, and split-up words. */
function plainCode(url) {
  let s = url.replace(/^\s*[a-z]+:/i, '');
  for (let i = 0; i < 5; i++) {
    const before = s;
    s = s.replace(/%([0-9a-f]{2})/gi, (_, h) => String.fromCharCode(parseInt(h, 16)));
    if (s === before) break;
  }
  s = s.replace(/\\x([0-9a-f]{2})|\\u([0-9a-f]{4})|\\u\{([0-9a-f]{1,6})\}/gi, (_, a, b, c) => {
    const n = parseInt(a || b || c, 16);
    return n <= 0x10ffff ? String.fromCodePoint(n) : '';
  });
  return s.replace(/\/\*[\s\S]*?\*\//g, '').replace(/(['"`])\s*\+\s*(['"`])/g, (m, a, b) => (a === b ? '' : m));
}

const ABILITIES = [
  ['wallet', /\b(ethereum|solana|web3|phantom|metamask|tronweb|keplr|bitcoin|coinbase|walletconnect|mnemonic|private_?key|seed_?phrase|secret_?phrase|eth_\w+|signtransaction|sendtransaction|personal_sign)\b/i, 'Uses a crypto wallet'],
  ['cookies', /\bcookie(store)?\b/i, 'Reads the cookies that keep you signed in'],
  ['storage', /\b(localstorage|sessionstorage|indexeddb)\b/i, 'Reads what the site has saved in your browser'],
  ['typing', /\bpasswords?\b|type\s*=\s*\\?["']?password|\b(keydown|keyup|keypress|onkey\w+)\b/i, 'Looks at passwords or what you type'],
  ['clipboard', /\bclipboard\b/i, 'Uses your clipboard'],
  ['loads', /createelement\s*\(\s*["'`]script|\bimport\s*\(|\bimportscripts\b|<script/i, 'Loads more code from the internet'],
  ['sends', /\b(fetch|xmlhttprequest|sendbeacon|websocket|eventsource)\b|new\s+image\b|\.(src|action)\s*=|\.submit\s*\(|window\s*\.\s*open|\bopen\s*\(|location(\.href)?\s*=|location\s*\.\s*(assign|replace)/i, 'Sends information or opens an address'],
  ['hidden', /\beval\b|\bnew\s+function\b|\bfunction\s*\(\s*["'`]|\batob\b|fromcharcode|\bunescape\b|settimeout\s*\(\s*["'`]|\[\s*["'`](constructor|cookie|eval|fetch)["'`]\s*\]/i, 'Hides part of what it does'],
];

/** Null for an ordinary address. Otherwise what the code can do, and whether that is a dangerous mix. */
function scanBookmark(url) {
  const scheme = /^[\s\u0000-\u0020]*([a-z][a-z0-9+.-]*):/i.exec(url || '')?.[1].toLowerCase();
  if (!['javascript', 'data', 'vbscript'].includes(scheme)) return null;
  const code = plainCode(url);
  const found = ABILITIES.filter(([, test]) => test.test(code));
  const has = id => found.some(f => f[0] === id);
  const hosts = [...new Set([...code.matchAll(/(?:https?|wss?):\/\/([a-z0-9.-]+\.[a-z]{2,}|\d+\.\d+\.\d+\.\d+)/gi)].map(m => m[1].toLowerCase()))];
  const personal = has('cookies') || has('storage') || has('typing') || has('clipboard');
  return {
    danger: has('wallet') || has('loads') || has('hidden') || (personal && has('sends')),
    can: found.map(f => f[2]),
    hosts: hosts.slice(0, 6),
  };
}

if (typeof module !== 'undefined') module.exports = { scanBookmark };
