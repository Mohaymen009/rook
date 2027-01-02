//! Browser settings Rook writes before the engine starts.
use crate::settings::{self, Files, Store};
use crate::vault::Vault;
use serde_json::{json, Map, Value};
use std::{fs, io, path::Path};

/// uBlock Origin as built into the engine.
const UBLOCK_ID: &str = "blockjmkbacgjkknlgpkjjiijinjdanf";

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Normal,
    Private,
    Tor,
    /// The streaming window, which has sign-ins of its own.
    Stream,
}

/// Where the engine sends its connections.
pub enum Route<'a> {
    Rules(&'a str),
    Socks(u16),
    /// The way Windows is set up.
    System,
}

pub fn set(root: &mut Value, path: &str, value: Value) {
    let mut at = root;
    for key in path.split('.') {
        if !at.is_object() {
            *at = Value::Object(Map::new());
        }
        at = at.as_object_mut().unwrap().entry(key).or_insert(Value::Null);
    }
    *at = value;
}

pub fn read(file: &Path) -> io::Result<Value> {
    match fs::read(file) {
        Ok(b) => serde_json::from_slice(&b).map_err(io::Error::from),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(json!({})),
        Err(e) => Err(e),
    }
}

pub fn write(file: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = file.with_extension("rook-tmp");
    fs::write(&tmp, data)?;
    fs::rename(tmp, file)
}

/// First-start choices go in once, so later changes in the browser's own settings stick.
/// The route is written on every start.
pub fn prepare(dir: &Path, mode: Mode, route: Route, services: &str, panel_id: &str, store: &Store, vault: Option<&Vault>) -> io::Result<()> {
    fs::create_dir_all(dir.join("Default"))?;
    let prefs_file = dir.join("Default").join("Preferences");
    let first = !prefs_file.exists();
    let mut p = read(&prefs_file)?;
    let state_file = dir.join("Local State");
    let mut s = read(&state_file)?;

    if first {
        for (path, value) in [
            ("search.suggest_enabled", json!(false)),
            ("https_only_mode_enabled", json!(true)),
        ] {
            set(&mut p, path, value);
        }
        set(&mut s, "dns_over_https", json!({ "mode": "secure", "templates": settings::QUAD9 }));
        if mode == Mode::Normal {
            set(&mut p, "extensions.pinned_extensions", json!([panel_id, UBLOCK_ID]));
        } else if mode == Mode::Stream {
            // These sites remember your device. Small random changes would make it a new one every time.
            set(&mut p, "helium.noise.enabled", json!(false));
        } else {
            let mut f = Files { prefs: p, guarded: json!({}), state: s, rook: json!({}) };
            settings::apply(&mut f, &store.strict());
            (p, s) = (f.prefs, f.state);
        }
        if mode == Mode::Tor {
            // Tor looks names up. Anything that tries to do it on this PC is sent to an address that
            // never answers, and "secure" means no fallback to an ordinary lookup.
            set(&mut s, "dns_over_https", json!({ "mode": "secure", "templates": "https://127.0.0.1:1/dns-query" }));
        }
    }
    if mode == Mode::Normal {
        store.add_new(&mut p, &mut s)?;
        store.apply_waiting(&mut p, &mut s)?;
    }
    let stream = mode == Mode::Stream;
    if stream && fs::read_dir(dir.join("WidevineCdm")).is_ok_and(|mut d| d.next().is_some()) {
        // You agreed to the video component when the first site asked. This window is for nothing else.
        set(&mut p, "profile.default_content_setting_values.helium_drm", json!(1));
    }
    for (path, value) in [
        // Rook has its own first page.
        ("helium.completed_onboarding", json!(true)),
        // The engine asks a server for extensions and dictionaries. That server is Rook, on this PC.
        // Private windows do without.
        ("helium.services.enabled", json!(mode == Mode::Normal || stream)),
        ("helium.services.user_consented", json!(mode == Mode::Normal || stream)),
        ("helium.services.origin_override", json!(services)),
        ("helium.services.schema_version", json!(3)),
        ("helium.services.disable_schema_alerts", json!(true)),
        // Despite its name this also covers the video component, which has to stay up to date.
        ("helium.services.browser_updates", json!(stream)),
        ("helium.services.connectivity_check", json!(false)),
        ("helium.services.ublock_assets", json!(false)),
        ("helium.services.web_push", json!(false)),
    ] {
        set(&mut p, path, value);
    }
    if stream {
        for part in ["bangs", "ext_proxy", "spellcheck_files"] {
            set(&mut p, &format!("helium.services.{part}"), json!(false));
        }
    }
    let proxy = match route {
        Route::System => json!({ "mode": "system" }),
        Route::Rules(url) => json!({ "mode": "pac_script", "pac_url": url, "pac_mandatory": true }),
        Route::Socks(port) => json!({ "mode": "fixed_servers", "server": format!("socks5://127.0.0.1:{port}"), "bypass_list": "" }),
    };
    // One copy for pages, one for the engine's own connections, which otherwise follow Windows' proxy search.
    set(&mut s, "proxy", proxy.clone());
    set(&mut p, "proxy", proxy);
    if let Some(v) = vault {
        v.put_back(&mut s);
    }
    write(&state_file, &serde_json::to_vec(&s)?)?;
    write(&prefs_file, &serde_json::to_vec(&p)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_later_changes() {
        let dir = std::env::temp_dir().join(format!("rook-test-{}", std::process::id()));
        let store = Store::new(&dir);
        prepare(&dir, Mode::Normal, Route::Rules("http://a/1"), "http://a", "abc", &store, None).unwrap();
        let file = dir.join("Default/Preferences");
        let mut p = read(&file).unwrap();
        assert_eq!(p["https_only_mode_enabled"], true);
        set(&mut p, "https_only_mode_enabled", json!(false));
        write(&file, &serde_json::to_vec(&p).unwrap()).unwrap();
        prepare(&dir, Mode::Normal, Route::Rules("http://a/2"), "http://a", "abc", &store, None).unwrap();
        let p = read(&file).unwrap();
        assert_eq!(p["https_only_mode_enabled"], false);
        assert_eq!(p["proxy"]["pac_url"], "http://a/2");
        fs::remove_dir_all(dir).unwrap();
    }
}
