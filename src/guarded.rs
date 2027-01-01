//! Settings the browser guards with a checksum, such as the search engine. It resets them when the
//! checksum doesn't fit, so Rook writes both.
use crate::crypt::hmac;
use crate::profile::set;
use crate::wide;
use serde_json::{json, Value};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::LookupAccountNameW;

/// (id, name, keyword, search address, suggestion address)
pub const ENGINES: [(&str, &str, &str, &str, &str); 8] = [
    ("duckduckgo", "DuckDuckGo", "duckduckgo.com", "https://duckduckgo.com/?q={searchTerms}", "https://duckduckgo.com/ac/?q={searchTerms}&type=list"),
    ("brave", "Brave Search", "search.brave.com", "https://search.brave.com/search?q={searchTerms}", "https://search.brave.com/api/suggest?q={searchTerms}"),
    ("startpage", "Startpage", "startpage.com", "https://www.startpage.com/sp/search?query={searchTerms}", "https://www.startpage.com/osuggestions?q={searchTerms}"),
    ("mojeek", "Mojeek", "mojeek.com", "https://www.mojeek.com/search?q={searchTerms}", ""),
    ("qwant", "Qwant", "qwant.com", "https://www.qwant.com/?q={searchTerms}", "https://api.qwant.com/v3/suggest/?q={searchTerms}&client=opensearch"),
    ("ecosia", "Ecosia", "ecosia.org", "https://www.ecosia.org/search?q={searchTerms}", "https://ac.ecosia.org/autocomplete?q={searchTerms}&type=list"),
    ("google", "Google", "google.com", "https://www.google.com/search?q={searchTerms}", "https://www.google.com/complete/search?client=chrome&q={searchTerms}"),
    ("bing", "Bing", "bing.com", "https://www.bing.com/search?q={searchTerms}", "https://www.bing.com/osjson.aspx?query={searchTerms}"),
];
const ENGINE: &str = "default_search_provider_data.template_url_data";
const STARTUP: &str = "session.restore_on_startup";

pub fn engine(file: &Value) -> Value {
    let data = &file["default_search_provider_data"]["template_url_data"];
    match data["keyword"].as_str() {
        None => json!("duckduckgo"),
        Some(k) => json!(ENGINES.iter().find(|e| e.2 == k).map_or("other", |e| e.0)),
    }
}

pub fn set_engine(file: &mut Value, id: &str) {
    let Some((_, name, keyword, url, suggest)) = ENGINES.iter().find(|e| e.0 == id) else { return };
    let host = url.split('/').nth(2).unwrap_or("");
    let n = ENGINES.iter().position(|e| e.0 == id).unwrap_or(0);
    let data = json!({
        "short_name": name, "keyword": keyword, "url": url, "suggestions_url": suggest, "favicon_url": format!("https://{host}/favicon.ico"),
        "id": "0", "prepopulate_id": 0, "safe_for_autoreplace": false, "input_encodings": ["UTF-8"], "is_active": 1,
        "synced_guid": format!("5f1b2c3d-7a10-4c00-8000-00000000000{n}"),
        "date_created": "0", "last_modified": "0", "last_visited": "0", "usage_count": 0,
    });
    put(file, ENGINE, data);
}

pub fn startup(file: &Value) -> Value {
    file["session"]["restore_on_startup"].as_u64().map_or(json!(5), |n| json!(n))
}
pub fn set_startup(file: &mut Value, v: &Value) {
    put(file, STARTUP, v.clone());
}

fn put(file: &mut Value, path: &str, v: Value) {
    let id = machine();
    let sum = checksum(&id, path, &text(&v));
    set(file, path, v);
    set(file, &format!("protection.macs.{path}"), json!(sum));
    // A second checksum with the browser's own key. It makes a new one when this is missing.
    let (parent, name) = path.rsplit_once('.').unwrap_or(("", path));
    let mut at = &mut file["protection"]["macs"];
    for key in parent.split('.') {
        at = &mut at[key];
    }
    if let Some(all) = at.as_object_mut() {
        all.remove(&format!("{name}_encrypted_hash"));
    }
    let all = checksum(&id, "", &text(&file["protection"]["macs"]));
    file["protection"]["super_mac"] = json!(all);
    if let Some(p) = file["protection"].as_object_mut() {
        p.remove("super_encrypted_hash");
    }
}

fn checksum(id: &str, path: &str, value: &str) -> String {
    hmac([id, path, value].concat().as_bytes()).iter().map(|b| format!("{b:02X}")).collect()
}

/// The value as Chromium writes it: names in order, nothing empty, and `<` spelled out.
fn text(v: &Value) -> String {
    fn sorted(v: &Value) -> Value {
        match v {
            Value::Object(m) => {
                let mut all: Vec<_> = m.iter().map(|(k, v)| (k.clone(), sorted(v))).filter(|(_, v)| !empty(v)).collect();
                all.sort_by(|a, b| a.0.cmp(&b.0));
                Value::Object(all.into_iter().collect())
            }
            other => other.clone(),
        }
    }
    sorted(v).to_string().replace('<', "\\u003C")
}
fn empty(v: &Value) -> bool {
    v.as_object().is_some_and(|m| m.is_empty()) || v.as_array().is_some_and(|a| a.is_empty())
}

/// The number Windows gives this PC. The browser mixes it into the checksum.
fn machine() -> String {
    let name = wide(std::env::var_os("COMPUTERNAME").unwrap_or_default());
    let (mut sid, mut size) = ([0u64; 16], 128u32);
    let (mut domain, mut length, mut kind) = ([0u16; 256], 256u32, 0);
    // SAFETY: every buffer is passed with its size. Windows allocates the text, which is copied and freed.
    unsafe {
        if LookupAccountNameW(null(), name.as_ptr(), sid.as_mut_ptr() as _, &mut size, domain.as_mut_ptr(), &mut length, &mut kind) == 0 {
            return String::new();
        }
        let mut out = null_mut();
        if ConvertSidToStringSidW(sid.as_mut_ptr() as _, &mut out) == 0 {
            return String::new();
        }
        let n = (0..).take_while(|i| *out.add(*i) != 0).count();
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(out, n));
        LocalFree(out as _);
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engines_are_remembered() {
        let mut f = json!({ "protection": { "macs": { "default_search_provider_data": { "template_url_data_encrypted_hash": "x" } }, "super_encrypted_hash": "x" } });
        assert_eq!(engine(&f), "duckduckgo");
        for e in ENGINES {
            set_engine(&mut f, e.0);
            assert_eq!(engine(&f), e.0);
        }
        set_startup(&mut f, &json!(1));
        assert_eq!(startup(&f), 1);
        assert!(!f.to_string().contains("encrypted_hash"));
        assert_eq!(f["protection"]["super_mac"].as_str().unwrap().len(), 64);
        assert!(machine().starts_with("S-1-5-21-"));
    }

    #[test]
    fn text_is_written_like_the_browser_does() {
        assert_eq!(text(&json!({ "b": "<a>", "a": [], "c": { "z": 1, "y": {} } })), "{\"b\":\"\\u003Ca>\",\"c\":{\"z\":1}}");
    }
}
