//! Builds the address blocklist from the filter lists already inside the engine.
use std::collections::BTreeSet;

/// Addresses Chromium itself may call. Websites do not need them.
const CALL_HOME: &[&str] = &[
    "accountcapabilities-pa.googleapis.com",
    "chromesyncpasswords-pa.googleapis.com",
    "clientservices.googleapis.com",
    "content-autofill.googleapis.com",
    "mtalk.google.com",
    "optimizationguide-pa.googleapis.com",
    "passwordsleakcheck-pa.googleapis.com",
    "safebrowsing.google.com",
    "safebrowsing.googleapis.com",
    "sb-ssl.google.com",
    "update.googleapis.com",
];

/// Lists are recognised by title, because their numbers change between engine versions.
const TITLES: &[&str] =
    &["Title: EasyList\n", "Title: EasyPrivacy\n", "Title: uBlock filters", "Blocklist for use with hosts files"];

const DIGITS: &[u8; 64] = b"-0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ_abcdefghijklmnopqrstuvwxyz";

const PAC: &str = r#"var D="%DANGER%",B="%BLOCK%",A="%ALLOW%",C="-0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ_abcdefghijklmnopqrstuvwxyz";
function part(x){x^=x>>>16;x=Math.imul(x,0x45d9f3b);x^=x>>>16;return C[x>>>12&63]+C[x>>>6&63]+C[x&63]}
function code(h){var a=0x811c9dc5,b=0x9e3779b9;for(var i=0;i<h.length;i++){var c=h.charCodeAt(i);a=Math.imul(a^c,0x01000193);b=Math.imul(b^c,0x85ebca6b)}return part(a)+part(b)}
function has(s,k){var lo=0,hi=s.length/6;while(lo<hi){var m=(lo+hi)>>1,w=s.substr(m*6,6);if(w===k)return true;if(w<k)lo=m+1;else hi=m}return false}
function FindProxyForURL(u,h){h=h.toLowerCase();if(h.slice(-1)===".")h=h.slice(0,-1);while(h.indexOf(".")>0){var k=code(h);if(has(D,k))return "PROXY 127.0.0.1:%PORT%";if(has(A,k))return "DIRECT";if(has(B,k))return "PROXY 127.0.0.1:%PORT%";h=h.slice(h.indexOf(".")+1)}return "DIRECT"}
"#;

/// The script for when there are no lists: every connection ends at Rook.
pub fn nothing(port: u16) -> String {
    format!("function FindProxyForURL(){{return \"PROXY 127.0.0.1:{port}\"}}")
}

/// Must match `code` in the script above.
fn code(host: &str) -> String {
    let (mut a, mut b) = (0x811c_9dc5_u32, 0x9e37_79b9_u32);
    for c in host.bytes() {
        a = (a ^ c as u32).wrapping_mul(0x0100_0193);
        b = (b ^ c as u32).wrapping_mul(0x85eb_ca6b);
    }
    let mut out = String::with_capacity(6);
    for mut x in [a, b] {
        x ^= x >> 16;
        x = x.wrapping_mul(0x045d_9f3b);
        x ^= x >> 16;
        for shift in [12, 6, 0] {
            out.push(DIGITS[(x >> shift & 63) as usize] as char);
        }
    }
    out
}

#[derive(Default)]
pub struct Lists {
    pub block: BTreeSet<String>,
    pub allow: BTreeSet<String>,
    /// Sites on a malware list. Kept apart so Rook can say why it stopped you.
    pub danger: BTreeSet<String>,
}

/// Lists of dangerous sites. The second one also names single files on otherwise normal sites.
const DANGER_TITLES: &[&str] = &["Title: uBlock filters \u{2013} Badware risks", "Title: Online Malicious URL Blocklist"];

pub fn is_host(s: &str) -> bool {
    s.len() < 254
        && s.contains('.')
        && !s.starts_with('.')
        && !s.ends_with('.')
        && s.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'.')
        && s.rsplit('.').next().is_some_and(|t| t.bytes().any(|c| c.is_ascii_lowercase()))
}

/// A site name or a plain number address.
pub fn is_address(s: &str) -> bool {
    is_host(s) || is_ip(s)
}

fn is_ip(s: &str) -> bool {
    s.parse::<std::net::Ipv4Addr>().is_ok()
}

fn titled(data: &[u8], titles: &[&str]) -> bool {
    let head = String::from_utf8_lossy(&data[..data.len().min(600)]);
    titles.iter().any(|t| head.contains(t))
}
pub fn wanted(data: &[u8]) -> bool {
    titled(data, TITLES)
}
pub fn about_danger(data: &[u8]) -> bool {
    titled(data, DANGER_TITLES)
}

/// Whole-site rules from the danger lists, and the addresses of single dangerous files.
pub fn read_danger(text: &str) -> (BTreeSet<String>, Vec<String>) {
    let (mut hosts, mut files) = (BTreeSet::new(), Vec::new());
    for rule in text.lines().filter_map(|l| l.trim().strip_prefix("||")) {
        let (address, options) = rule.rsplit_once('$').unwrap_or((rule, "all"));
        let whole_page = options.split(',').all(|o| ["doc", "document", "all", "popup"].contains(&o));
        let Some(address) = address.strip_suffix('^').filter(|_| whole_page) else { continue };
        if is_host(address) || is_ip(address) {
            hosts.insert(address.to_string());
        } else if address.contains('/') && !address.contains('*') {
            files.push(address.to_string());
        }
    }
    (hosts, files)
}

/// The host and the parents it belongs to: a.b.c gives a.b.c, b.c.
fn parents(host: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(host), |h| h.split_once('.').map(|(_, p)| p)).filter(|h| h.contains('.'))
}

/// FNV-1a, one letter at a time.
fn add(code: u64, letter: u8) -> u64 {
    (code ^ letter as u64).wrapping_mul(0x0100_0000_01b3)
}
const EMPTY: u64 = 0xcbf2_9ce4_8422_2325;

/// Stores the addresses of dangerous files as sorted numbers of 8 bytes, a tenth of what the text takes.
pub fn pack_files<'a>(files: impl Iterator<Item = &'a str>) -> Vec<u8> {
    let codes: BTreeSet<u64> = files.map(|f| f.bytes().fold(EMPTY, add)).collect();
    codes.iter().flat_map(|c| c.to_le_bytes()).collect()
}

fn listed(list: &[u8], code: u64) -> bool {
    let (mut low, mut high) = (0, list.len() / 8);
    while low < high {
        let middle = (low + high) / 2;
        match u64::from_le_bytes(list[middle * 8..middle * 8 + 8].try_into().unwrap()).cmp(&code) {
            std::cmp::Ordering::Equal => return true,
            std::cmp::Ordering::Less => low = middle + 1,
            std::cmp::Ordering::Greater => high = middle,
        }
    }
    false
}

/// True if this exact address, or something below it, is on the list of dangerous files.
pub fn is_dangerous_file(list: &[u8], url: &str) -> bool {
    let Some((_, rest)) = url.split_once("://") else { return false };
    let (host, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let host = host.rsplit('@').next().unwrap_or("").to_ascii_lowercase();
    let ends = |next: Option<&u8>| next.is_none_or(|c| !(c.is_ascii_alphanumeric() || b"_-.%".contains(c)));
    let found = parents(&host).any(|h| {
        let (name, mut code) = (format!("{h}{path}").into_bytes(), EMPTY);
        name.iter().enumerate().any(|(i, letter)| {
            code = add(code, *letter);
            ends(name.get(i + 1)) && listed(list, code)
        })
    });
    found
}

impl Lists {
    pub fn build<'a>(texts: impl Iterator<Item = &'a str>) -> Lists {
        let mut l = Lists { block: CALL_HOME.iter().map(|s| s.to_string()).collect(), ..Lists::default() };
        let (mut cancelled, mut needed) = (BTreeSet::new(), BTreeSet::new());
        for line in texts.flat_map(str::lines).map(str::trim) {
            if let Some(host) = line.strip_prefix("127.0.0.1 ").or_else(|| line.strip_prefix("0.0.0.0 ")) {
                if is_host(host) {
                    l.block.insert(host.into());
                }
                continue;
            }
            let (rule, exception) = match line.strip_prefix("@@||") {
                Some(r) => (r, true),
                None => match line.strip_prefix("||") {
                    Some(r) => (r, false),
                    None => continue,
                },
            };
            let host = rule.split(['^', '/', '$', '*', ':', '|', '?']).next().unwrap_or("");
            if !is_host(host) {
                continue;
            }
            let options = rule.rsplit_once('$').map_or("", |(_, o)| o);
            let has = |names: &[&str]| options.split(',').any(|o| names.contains(&o.split('=').next().unwrap_or("")));
            if exception {
                // An exception for named websites: some of them check that this address answers, to find out
                // whether you block ads. It is left to uBlock Origin, which knows the page and blocks it elsewhere.
                // A general one means the address is needed everywhere.
                if has(&["domain", "from"]) && !has(&["badfilter", "ghide", "generichide", "ehide", "elemhide", "shide", "specifichide"]) {
                    needed.insert(host.to_string());
                }
                if !has(&["domain", "from", "badfilter", "ghide", "generichide", "ehide", "elemhide", "shide", "specifichide", "popup"]) {
                    l.allow.insert(host.into());
                }
            } else if rule[host.len()..].starts_with("^$") && has(&["badfilter"]) && !has(&["csp", "domain", "from"]) {
                cancelled.insert(host.to_string());
            } else if &rule[host.len()..] == "^" {
                l.block.insert(host.into());
            }
        }
        l.block.retain(|h| !cancelled.contains(h));
        for h in needed.iter().flat_map(|h| parents(h)) {
            l.block.remove(h);
        }
        for h in CALL_HOME {
            l.allow.remove(*h);
        }
        let keep = l.block.iter().filter(|h| !l.redundant(h)).cloned().collect();
        l.block = keep;
        l
    }

    /// A name whose parent is already blocked adds nothing, unless an exception sits between them.
    fn redundant(&self, host: &str) -> bool {
        if self.allow.contains(host) {
            return true;
        }
        let mut p = host;
        while let Some(i) = p.find('.') {
            p = &p[i + 1..];
            if self.allow.contains(p) {
                return false;
            }
            if self.block.contains(p) {
                return true;
            }
        }
        false
    }

    /// The script the engine asks before every connection. Chromium refuses scripts over 1 MB,
    /// so each name is stored as a 36-bit code in one sorted string.
    pub fn pac(&self, port: u16) -> String {
        let join = |set: &BTreeSet<String>| {
            let codes: BTreeSet<String> = set.iter().map(|h| code(h)).collect();
            codes.into_iter().collect::<String>()
        };
        PAC.replace("%DANGER%", &join(&self.danger)).replace("%BLOCK%", &join(&self.block)).replace("%ALLOW%", &join(&self.allow)).replace("%PORT%", &port.to_string())
    }

    /// Your own exception beats both lists.
    pub fn permit(&mut self, host: &str) {
        self.block.remove(host);
        self.danger.remove(host);
        self.allow.insert(host.into());
    }

    /// Why a host is blocked, in the same order the script decides.
    pub fn why(&self, host: &str) -> &'static str {
        for h in parents(host) {
            if self.danger.contains(h) {
                return "danger";
            }
            if self.allow.contains(h) {
                return "";
            }
            if self.block.contains(h) {
                return "tracker";
            }
        }
        ""
    }

    pub fn save(&self) -> String {
        let mut s = String::new();
        self.block.iter().for_each(|h| s += &format!("{h}\n"));
        self.allow.iter().for_each(|h| s += &format!("@{h}\n"));
        self.danger.iter().for_each(|h| s += &format!("!{h}\n"));
        s
    }

    pub fn load(text: &str) -> Lists {
        let mut l = Lists::default();
        for line in text.lines() {
            match line.split_at_checked(1) {
                Some(("@", h)) => l.allow.insert(h.into()),
                Some(("!", h)) => l.danger.insert(h.into()),
                _ => l.block.insert(line.into()),
            };
        }
        l
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "||ads.example^\n||x.ads.example^\n||cdn.test^$third-party\n@@||ok.ads.example^$script\n||deep.ok.ads.example^\n127.0.0.1 old.test\n||1.2.3.4^\n||path.test/ad^\n@@||mtalk.google.com^\n||short.test^\n||short.test^$badfilter\n||big.test^\n@@||big.test/a.js$script,domain=one.test\n@@||big.test^$ghide";

    #[test]
    fn reads_rules() {
        let l = Lists::build([SAMPLE].into_iter());
        for h in ["ads.example", "old.test", "deep.ok.ads.example", "mtalk.google.com"] {
            assert!(l.block.contains(h), "{h}");
        }
        for h in ["x.ads.example", "cdn.test", "1.2.3.4", "path.test", "short.test", "big.test"] {
            assert!(!l.block.contains(h), "{h}");
        }
        assert!(l.allow.contains("ok.ads.example"));
    }

    #[test]
    fn saves_and_loads() {
        let l = Lists::build([SAMPLE].into_iter());
        let m = Lists::load(&l.save());
        assert_eq!((l.block, l.allow), (m.block, m.allow));
    }

    #[test]
    fn reads_danger_lists() {
        let (hosts, files) = read_danger("||bad.test^$document\n||fake.test^$doc\n||1.2.3.4^$document\n||maybe.test^$doc,domain=x.test\n||share.test/u/evil.zip^$document\n||pics.test/a.js$script\n||raw.test^");
        assert_eq!(hosts.into_iter().collect::<Vec<_>>(), ["1.2.3.4", "bad.test", "fake.test", "raw.test"]);
        assert_eq!(files, ["share.test/u/evil.zip"]);
        let list = pack_files(files.iter().map(String::as_str).chain(["other.test/a", "z.test/b"]));
        assert_eq!(list.len(), 24);
        assert!(!is_dangerous_file(&[], "https://share.test/u/evil.zip"));
        assert!(is_dangerous_file(&list, "https://share.test/u/evil.zip"));
        assert!(is_dangerous_file(&list, "http://www.share.test/u/evil.zip?x=1"));
        assert!(!is_dangerous_file(&list, "https://share.test/u/evil.zip2"));
        assert!(is_dangerous_file(&list, "https://z.test/b/c") && !is_dangerous_file(&list, "https://share.test/u/"));
        assert!(!is_dangerous_file(&list, "https://notshare.test/u/evil.zip"));
    }

    #[test]
    fn explains_and_permits() {
        let mut l = Lists::default();
        l.danger.insert("bad.test".into());
        l.block.insert("ads.test".into());
        assert_eq!((l.why("www.bad.test"), l.why("x.ads.test"), l.why("ok.test")), ("danger", "tracker", ""));
        l.permit("bad.test");
        assert_eq!(l.why("bad.test"), "");
    }
}
