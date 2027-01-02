//! Every setting Rook manages, and what each of the three choices sets it to.
//! The browser's own files stay the only record of browser settings, so changes made in the
//! browser's settings pages show up here and are never overwritten.
use crate::guarded;
use crate::profile::{read, set, write};
use serde_json::{json, Map, Value};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq)]
enum Place {
    /// The profile's settings.
    Prefs,
    /// Settings shared by all profiles.
    State,
    /// Rook's own file.
    Rook,
    /// Encrypted DNS, which is stored as two linked values.
    Dns,
    /// The search engine, and what opens first. The browser guards these two.
    Engine,
    Startup,
}
use Place::*;

struct Item {
    id: &'static str,
    place: Place,
    paths: &'static [&'static str],
    /// What the browser uses when nothing is stored.
    default: &'static str,
    /// In the order of `CHOICES`. Empty when the three choices leave it alone.
    values: [&'static str; 3],
    allowed: &'static [&'static str],
}

pub const CHOICES: [&str; 3] = ["speed", "privacy", "security"];

const SWITCH: &[&str] = &["true", "false"];
/// 1 allow, 2 block, 3 ask.
const ASK: &[&str] = &["2", "3"];
const ALLOW: &[&str] = &["1", "2"];

macro_rules! site {
    ($($name:literal),+) => { &[$(concat!("profile.default_content_setting_values.", $name)),+] };
}

const fn item(id: &'static str, place: Place, paths: &'static [&'static str], default: &'static str, values: [&'static str; 3], allowed: &'static [&'static str]) -> Item {
    Item { id, place, paths, default, values, allowed }
}

const ITEMS: &[Item] = &[
    item("danger", Rook, &["danger"], "true", ["true", "true", "true"], SWITCH),
    item("bookmarks", Rook, &["bookmarks"], "true", ["true", "true", "true"], SWITCH),
    item("downloads", Rook, &["downloads"], "true", ["false", "true", "true"], SWITCH),
    item("extensions", Rook, &["extensions"], "true", ["false", "true", "true"], SWITCH),
    item("popupNotice", Rook, &["popupNotice"], "true", ["true", "true", "true"], SWITCH),
    item("streaming", Rook, &["streaming"], "true", ["true", "true", "true"], SWITCH),
    item("updates", Rook, &["updates"], "\"auto\"", ["", "", ""], &["\"auto\"", "\"ask\"", "\"off\""]),
    item("optimizer", Prefs, site!("javascript_optimizer"), "1", ["1", "2", "1"], ALLOW),
    item("https", Prefs, &["https_only_mode_enabled"], "false", ["true", "true", "true"], SWITCH),
    item("dns", Dns, &[], "\"system\"", ["\"cloudflare\"", "\"quad9\"", "\"quad9\""], &["\"quad9\"", "\"cloudflare\"", "\"system\""]),
    item("webrtc", Prefs, &["webrtc.ip_handling_policy"], "\"default_public_interface_only\"", ["\"default_public_interface_only\"", "\"disable_non_proxied_udp\"", "\"default_public_interface_only\""], &["\"default_public_interface_only\"", "\"disable_non_proxied_udp\""]),
    item("cookies", Prefs, &["profile.cookie_controls_mode"], "1", ["1", "1", "1"], &["0", "1"]),
    item("noise", Prefs, &["helium.noise.enabled"], "true", ["false", "true", "true"], SWITCH),
    item("gpc", Prefs, &["helium.global_privacy_control"], "false", ["true", "true", "true"], SWITCH),
    item("clearHistory", Prefs, &["browser.clear_data.browsing_history_on_exit", "browser.clear_data.download_history_on_exit", "browser.clear_data.cache_on_exit"], "false", ["false", "true", "false"], SWITCH),
    item("clearCookies", Prefs, &["browser.clear_data.cookies_on_exit"], "false", ["false", "false", "false"], SWITCH),
    item("location", Prefs, site!("geolocation"), "3", ["3", "2", "3"], ASK),
    item("camera", Prefs, site!("media_stream_camera"), "3", ["3", "3", "3"], ASK),
    item("microphone", Prefs, site!("media_stream_mic"), "3", ["3", "3", "3"], ASK),
    item("notifications", Prefs, site!("notifications"), "3", ["3", "2", "2"], ASK),
    item("popups", Prefs, site!("popups"), "2", ["2", "2", "2"], ALLOW),
    item("clipboard", Prefs, site!("clipboard"), "3", ["3", "3", "3"], ASK),
    item("files", Prefs, site!("file_system_write_guard"), "3", ["3", "3", "3"], ASK),
    item("manyDownloads", Prefs, site!("automatic_downloads"), "3", ["3", "3", "3"], ASK),
    item("devices", Prefs, site!("usb_guard", "serial_guard", "hid_guard", "bluetooth_guard", "midi_sysex"), "3", ["3", "2", "2"], ASK),
    item("localNetwork", Prefs, site!("local_network", "local_network_access", "loopback_network"), "3", ["3", "2", "3"], ASK),
    item("sensors", Prefs, site!("sensors"), "1", ["1", "2", "1"], ALLOW),
    item("deviceDetails", Prefs, site!("local_fonts", "window_placement", "idle_detection"), "3", ["3", "2", "3"], ASK),
    item("passwords", Prefs, &["credentials_enable_service", "credentials_enable_passkeys"], "true", ["true", "true", "true"], SWITCH),
    item("autoSignIn", Prefs, &["credentials_enable_autosignin"], "true", ["true", "false", "true"], SWITCH),
    item("addresses", Prefs, &["autofill.profile_enabled"], "true", ["true", "true", "true"], SWITCH),
    item("cards", Prefs, &["autofill.credit_card_enabled"], "true", ["true", "true", "true"], SWITCH),
    item("store", Prefs, &["helium.services.ext_proxy"], "true", ["true", "true", "true"], SWITCH),
    item("dictionaries", Prefs, &["helium.services.spellcheck_files"], "true", ["true", "true", "true"], SWITCH),
    item("bangs", Prefs, &["helium.services.bangs"], "true", ["true", "true", "true"], SWITCH),
    item("search", Engine, &[], "", ["", "", ""], &["\"duckduckgo\"", "\"brave\"", "\"startpage\"", "\"mojeek\"", "\"qwant\"", "\"ecosia\"", "\"google\"", "\"bing\""]),
    item("startup", Startup, &[], "", ["", "", ""], &["1", "5"]),
    item("memorySaver", State, &["performance_tuning.high_efficiency_mode.state"], "2", ["2", "2", "2"], &["0", "2"]),
];

/// Both of these refuse to look up known malware sites. They are reached by number, each with a
/// spare, because looking up their names first would be slow and wouldn't be encrypted.
pub const QUAD9: &str = "https://9.9.9.9/dns-query https://149.112.112.112/dns-query";
const CLOUDFLARE: &str = "https://1.1.1.2/dns-query https://1.0.0.2/dns-query";

fn value(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or(Value::Null)
}

fn find<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(root, |at, key| at.get(key))
}

pub struct Files {
    pub prefs: Value,
    /// The settings the browser guards.
    pub guarded: Value,
    pub state: Value,
    pub rook: Value,
}

impl Item {
    fn get(&self, f: &Files) -> Value {
        let root = match self.place {
            Prefs => &f.prefs,
            State => &f.state,
            Rook => &f.rook,
            Engine => return guarded::engine(&f.guarded),
            Startup => return guarded::startup(&f.guarded),
            Dns => {
                let template = find(&f.state, "dns_over_https.templates").and_then(Value::as_str).unwrap_or("");
                return json!(match template {
                    QUAD9 => "quad9",
                    CLOUDFLARE => "cloudflare",
                    "" => "system",
                    _ => "other",
                });
            }
        };
        find(root, self.paths[0]).cloned().unwrap_or_else(|| value(self.default))
    }

    fn put(&self, f: &mut Files, v: &Value) {
        let root = match self.place {
            Prefs => &mut f.prefs,
            State => &mut f.state,
            Rook => &mut f.rook,
            Engine => return guarded::set_engine(&mut f.guarded, v.as_str().unwrap_or("")),
            Startup => return guarded::set_startup(&mut f.guarded, v),
            Dns => {
                let (mode, template) = match v.as_str() {
                    Some("quad9") => ("secure", QUAD9),
                    Some("cloudflare") => ("secure", CLOUDFLARE),
                    _ => ("automatic", ""),
                };
                set(&mut f.state, "dns_over_https", json!({ "mode": mode, "templates": template }));
                return;
            }
        };
        for path in self.paths {
            set(root, path, v.clone());
        }
        if self.id == "location" {
            set(root, "profile.default_content_setting_values.geolocation_with_options", json!({ "approximate": v, "precise": v }));
        }
    }
}

/// The values one of the three choices stands for.
pub fn choice(name: &str) -> Option<Map<String, Value>> {
    let i = CHOICES.iter().position(|c| *c == name)?;
    Some(ITEMS.iter().filter(|it| !it.values[i].is_empty()).map(|it| (it.id.to_string(), value(it.values[i]))).collect())
}

/// Refuses anything that isn't a known setting with one of its known values.
pub fn valid(changes: &Map<String, Value>) -> bool {
    changes.iter().all(|(id, v)| ITEMS.iter().any(|it| it.id == id && it.allowed.iter().any(|a| value(a) == *v)))
}

pub fn apply(f: &mut Files, changes: &Map<String, Value>) {
    for it in ITEMS {
        if let Some(v) = changes.get(it.id) {
            it.put(f, v);
        }
    }
}

fn current(f: &Files) -> Map<String, Value> {
    ITEMS.iter().map(|it| (it.id.to_string(), it.get(f))).collect()
}

/// Rook's own file: its own settings, and changes waiting for the next start.
pub struct Store {
    file: PathBuf,
    profile: PathBuf,
}

/// The browser's file for the settings it guards.
pub const GUARDED: &str = "Secure Preferences";
const WAITING: &str = "waiting";
const CHOSEN: &str = "chosen";
/// Which set of settings has been written into the browser's files.
const LEVEL: &str = "level";
const NEW: [&str; 7] = ["passwords", "autoSignIn", "addresses", "cards", "store", "dictionaries", "bangs"];

impl Store {
    pub fn new(data: &Path) -> Store {
        Store { file: data.join("settings.json"), profile: data.join("profile") }
    }

    fn rook(&self) -> io::Result<Value> {
        read(&self.file)
    }

    fn save(&self, v: &Value) -> io::Result<()> {
        write(&self.file, serde_json::to_string_pretty(v)?.as_bytes())
    }

    fn files(&self) -> io::Result<Files> {
        Ok(Files { prefs: read(&self.profile.join("Default").join("Preferences"))?, guarded: read(&self.profile.join("Default").join(GUARDED))?, state: read(&self.profile.join("Local State"))?, rook: self.rook()? })
    }

    pub fn chosen(&self) -> bool {
        self.rook().is_ok_and(|v| v[CHOSEN].is_string())
    }

    pub fn on(&self, id: &str) -> bool {
        self.rook().is_ok_and(|v| v[id] != json!(false))
    }

    /// One of Rook's own settings that isn't a switch.
    pub fn text(&self, id: &str) -> String {
        let stored = self.rook().ok().and_then(|v| v[id].as_str().map(String::from));
        stored.unwrap_or_else(|| ITEMS.iter().find(|it| it.id == id).and_then(|it| value(it.default).as_str().map(String::from)).unwrap_or_default())
    }

    pub fn clears_history(&self) -> io::Result<bool> {
        Ok(current(&self.files()?)["clearHistory"] == json!(true))
    }

    /// What the settings page shows.
    pub fn report(&self) -> io::Result<Value> {
        let f = self.files()?;
        let mut now = current(&f);
        let waiting = f.rook[WAITING].as_object().cloned().unwrap_or_default();
        now.extend(waiting.iter().map(|(k, v)| (k.clone(), v.clone())));
        let same = CHOICES.iter().find(|c| choice(c).is_some_and(|m| m.iter().all(|(k, v)| now.get(k) == Some(v))));
        Ok(json!({ "values": now, "choice": same, "chosen": f.rook[CHOSEN], "restart": !waiting.is_empty() }))
    }

    /// Rook's own switches change at once. The rest wait, because the browser reads them when it starts.
    pub fn change(&self, changes: &Map<String, Value>) -> io::Result<()> {
        let mut f = self.files()?;
        let now = current(&f);
        let mut waiting = f.rook[WAITING].as_object().cloned().unwrap_or_default();
        for it in ITEMS {
            let Some(v) = changes.get(it.id) else { continue };
            if it.place == Rook && it.id != "danger" {
                it.put(&mut f, v);
            } else if now.get(it.id) == Some(v) {
                waiting.remove(it.id);
            } else {
                waiting.insert(it.id.into(), v.clone());
            }
        }
        f.rook[WAITING] = waiting.into();
        self.save(&f.rook)
    }

    /// Earlier versions of Rook kept these off. This switches them on, once.
    pub fn add_new(&self, prefs: &mut Value, state: &mut Value) -> io::Result<()> {
        let mut rook = self.rook()?;
        let level = rook[LEVEL].as_u64().unwrap_or(0);
        if level >= 3 {
            return Ok(());
        }
        let mut all = choice(rook[CHOSEN].as_str().unwrap_or("security")).unwrap_or_default();
        all.retain(|id, _| id == "memorySaver" || (level < 2 && NEW.contains(&id.as_str())));
        rook[LEVEL] = json!(3);
        let mut f = Files { prefs: prefs.take(), guarded: json!({}), state: state.take(), rook };
        apply(&mut f, &all);
        (*prefs, *state) = (f.prefs, f.state);
        self.save(&f.rook)
    }

    pub fn choose(&self, name: &str) -> io::Result<()> {
        let all = choice(name).ok_or_else(|| crate::fail("unknown choice"))?;
        self.change(&all)?;
        let mut v = self.rook()?;
        if !v[CHOSEN].is_string() {
            // Everything is written out the first time, so nothing depends on what the browser assumes.
            let mut waiting = v[WAITING].as_object().cloned().unwrap_or_default();
            waiting.extend(ITEMS.iter().filter(|it| it.place != Rook || it.id == "danger").filter_map(|it| Some((it.id.to_string(), all.get(it.id)?.clone()))));
            v[WAITING] = waiting.into();
        }
        v[CHOSEN] = json!(name);
        self.save(&v)
    }

    /// Moves waiting changes into the browser's files. Only while the browser is closed.
    pub fn apply_waiting(&self, prefs: &mut Value, state: &mut Value) -> io::Result<()> {
        let rook = self.rook()?;
        let Some(waiting) = rook[WAITING].as_object().filter(|w| !w.is_empty()).cloned() else { return Ok(()) };
        let file = self.profile.join("Default").join(GUARDED);
        let mut f = Files { prefs: prefs.take(), guarded: read(&file)?, state: state.take(), rook };
        apply(&mut f, &waiting);
        if waiting.keys().any(|id| ITEMS.iter().any(|it| it.id == id && matches!(it.place, Engine | Startup))) {
            write(&file, &serde_json::to_vec(&f.guarded)?)?;
        }
        f.rook[WAITING] = json!({});
        *prefs = f.prefs;
        *state = f.state;
        self.save(&f.rook)
    }

    /// Private windows always use the strict values, but keep your choice about script speed.
    pub fn strict(&self) -> Map<String, Value> {
        let mut m = choice("privacy").unwrap_or_default();
        if let Ok(f) = self.files() {
            m.insert("optimizer".into(), current(&f)["optimizer"].clone());
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(name: &str) -> (Store, PathBuf) {
        let dir = std::env::temp_dir().join(format!("rook-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("profile/Default")).unwrap();
        (Store::new(&dir), dir)
    }

    #[test]
    fn choices_use_allowed_values() {
        for c in CHOICES {
            assert!(valid(&choice(c).unwrap()), "{c}");
        }
        assert!(!valid(json!({ "proxy": true }).as_object().unwrap()));
        assert!(!valid(json!({ "camera": 1 }).as_object().unwrap()));
        assert!(!valid(json!({ "dns": "https://evil.test" }).as_object().unwrap()));
    }

    #[test]
    fn new_settings_are_switched_on_once() {
        let (s, dir) = store("level");
        s.save(&json!({ "chosen": "security", "level": 2 })).unwrap();
        let (mut p, mut l) = (json!({ "credentials_enable_service": false }), json!({ "performance_tuning": { "high_efficiency_mode": { "state": 0 } } }));
        s.add_new(&mut p, &mut l).unwrap();
        // What you changed since the last version stays.
        assert_eq!((&p["credentials_enable_service"], &l["performance_tuning"]["high_efficiency_mode"]["state"]), (&json!(false), &json!(2)));
        l["performance_tuning"]["high_efficiency_mode"]["state"] = json!(0);
        s.add_new(&mut p, &mut l).unwrap();
        assert_eq!(l["performance_tuning"]["high_efficiency_mode"]["state"], 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_choice_reaches_the_browser_and_is_recognised() {
        let (s, dir) = store("choice");
        assert!(!s.chosen());
        s.choose("privacy").unwrap();
        assert!(s.chosen());
        assert_eq!(s.report().unwrap()["restart"], true);
        let (mut p, mut l) = (json!({ "kept": 1 }), json!({}));
        s.apply_waiting(&mut p, &mut l).unwrap();
        assert_eq!(p["kept"], 1);
        assert_eq!(p["profile"]["default_content_setting_values"]["notifications"], 2);
        assert_eq!(l["dns_over_https"]["mode"], "secure");
        assert_eq!(l["performance_tuning"]["high_efficiency_mode"]["state"], 2);
        assert_eq!(p["profile"]["cookie_controls_mode"], 1);
        write(&dir.join("profile/Default/Preferences"), p.to_string().as_bytes()).unwrap();
        write(&dir.join("profile/Local State"), l.to_string().as_bytes()).unwrap();
        let r = s.report().unwrap();
        assert_eq!((&r["choice"], &r["restart"]), (&json!("privacy"), &json!(false)));
        s.change(json!({ "camera": 2 }).as_object().unwrap()).unwrap();
        let r = s.report().unwrap();
        assert_eq!((&r["choice"], &r["restart"]), (&Value::Null, &json!(true)));
        s.change(json!({ "camera": 3 }).as_object().unwrap()).unwrap();
        assert_eq!(s.report().unwrap()["restart"], false);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
