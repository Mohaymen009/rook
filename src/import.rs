//! Brings bookmarks, history, cookies, passwords and more over from another browser.
//!
//! It happens in two steps. `look` copies the other browser's files into Rook's own folder and reports what
//! is in them. Nothing in the other browser is changed. `apply` moves the chosen parts into Rook while
//! Rook's engine is closed, and deletes the copies.
//!
//! What another browser sealed for itself alone stays sealed. Rook counts those entries and says so.
use crate::crypt::{self, browser_key, browser_open, browser_seal, windows_seal};
use crate::lists::Lists;
use crate::profile::{read, set, write};
use crate::sqlite::{Cell, Db};
use crate::{fail, in_use};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{fs, io};

/// (id, name, in the roaming folder, folder)
const KNOWN: [(&str, &str, bool, &str); 12] = [
    ("chrome", "Google Chrome", false, "Google/Chrome/User Data"),
    ("edge", "Microsoft Edge", false, "Microsoft/Edge/User Data"),
    ("brave", "Brave", false, "BraveSoftware/Brave-Browser/User Data"),
    ("opera", "Opera", true, "Opera Software/Opera Stable"),
    ("operagx", "Opera GX", true, "Opera Software/Opera GX Stable"),
    ("operaair", "Opera Air", true, "Opera Software/Opera Air Stable"),
    ("vivaldi", "Vivaldi", false, "Vivaldi/User Data"),
    ("chromium", "Chromium", false, "Chromium/User Data"),
    ("chromebeta", "Chrome Beta", false, "Google/Chrome Beta/User Data"),
    ("edgebeta", "Edge Beta", false, "Microsoft/Edge Beta/User Data"),
    ("yandex", "Yandex Browser", false, "Yandex/YandexBrowser/User Data"),
    ("thorium", "Thorium", false, "Thorium/User Data"),
];

const PROGRAMS: [&str; 15] = [".exe", ".msi", ".scr", ".bat", ".cmd", ".ps1", ".vbs", ".hta", ".jar", ".iso", ".img", ".lnk", ".msix", ".appx", ".reg"];
const PURPOSE: &[u8] = b"Rook browser import";
/// From the year 1601, which browsers count from, to 1970.
const SINCE_1601: i64 = 11_644_473_600_000_000;

fn base(name: &str) -> PathBuf {
    #[cfg(feature = "testing")]
    if let Some(p) = std::env::var_os("ROOK_IMPORT_ROOT") {
        return PathBuf::from(p).join(name);
    }
    PathBuf::from(std::env::var_os(name).unwrap_or_default())
}

struct Browser {
    id: String,
    name: String,
    dir: PathBuf,
}

/// Browsers with at least one profile on this PC.
fn browsers() -> Vec<Browser> {
    let (local, roaming) = (base("LOCALAPPDATA"), base("APPDATA"));
    let mut all: Vec<Browser> =
        KNOWN.iter().map(|(id, name, r, path)| Browser { id: id.to_string(), name: name.to_string(), dir: if *r { &roaming } else { &local }.join(path) }).collect();
    // Other Chromium browsers keep to the same layout: company, browser, "User Data".
    for company in fs::read_dir(&local).into_iter().flatten().flatten() {
        for app in fs::read_dir(company.path()).into_iter().flatten().flatten() {
            let dir = app.path().join("User Data");
            if dir.join("Local State").is_file() && dir.join("Default/History").is_file() && !all.iter().any(|b| b.dir == dir) {
                let name = app.file_name().to_string_lossy().into_owned();
                all.push(Browser { id: format!("other-{name}"), name, dir });
            }
        }
    }
    all.retain(|b| !profiles(&b.dir).is_empty());
    all
}

/// (folder, name), the most recently used first.
fn profiles(dir: &Path) -> Vec<(PathBuf, String)> {
    let names = read(&dir.join("Local State")).unwrap_or_default();
    let mut all: Vec<(SystemTime, PathBuf, String)> = Vec::new();
    let mut add = |path: PathBuf, folder: &str| {
        if !path.join("Preferences").is_file() || ["System Profile", "Guest Profile"].contains(&folder) {
            return;
        }
        let used = fs::metadata(path.join("Preferences")).and_then(|m| m.modified()).unwrap_or(UNIX_EPOCH);
        let name = names["profile"]["info_cache"][folder]["name"].as_str().filter(|n| !n.is_empty());
        all.push((used, path, name.unwrap_or(if folder == "Default" { "Main profile" } else { folder }).to_string()));
    };
    add(dir.to_path_buf(), "Default");
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        add(e.path(), &e.file_name().to_string_lossy());
    }
    all.sort_by(|a, b| b.0.cmp(&a.0));
    all.into_iter().map(|(_, p, n)| (p, n)).collect()
}

pub fn find() -> Value {
    let all = browsers().into_iter().map(|b| {
        let p: Vec<String> = profiles(&b.dir).into_iter().map(|(_, n)| n).collect();
        json!({ "id": b.id, "name": b.name, "profiles": p, "open": in_use(&b.dir) })
    });
    all.collect()
}

fn stage(data: &Path) -> PathBuf {
    data.join("import")
}
pub fn cancel(data: &Path) -> io::Result<()> {
    match fs::remove_dir_all(stage(data)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}
/// Copies that nobody decided about, for example because Rook was closed halfway.
pub fn clean(data: &Path) {
    if !stage(data).join("plan.json").exists() {
        let _ = cancel(data);
    }
}

/// A copy of a database together with the files that hold its latest changes.
fn copy(from: &Path, to: &Path) -> io::Result<bool> {
    if !from.is_file() {
        return Ok(false);
    }
    fs::copy(from, to)?;
    for end in ["-wal", "-journal"] {
        let with = |p: &Path| PathBuf::from(format!("{}{end}", p.display()));
        if with(from).is_file() {
            fs::copy(with(from), with(to))?;
        }
    }
    Ok(true)
}

pub fn host(url: &str) -> String {
    let Some((_, rest)) = url.split_once("://") else { return String::new() };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest[..end].rsplit('@').next().unwrap_or("");
    host.split(':').next().unwrap_or("").trim_start_matches('.').to_ascii_lowercase()
}

fn walk(node: &Value, each: &mut impl FnMut(&Value)) {
    each(node);
    node["children"].as_array().into_iter().flatten().for_each(|c| walk(c, each));
}

/// The places bookmarks are kept in: (which of Rook's places it belongs to, whether it needs a folder of its
/// own there, the place itself).
fn places(file: &Value) -> Vec<(&'static str, bool, &Value)> {
    let mut all = Vec::new();
    for (name, v) in file["roots"].as_object().into_iter().flatten() {
        match name.as_str() {
            "bookmark_bar" => all.push(("bookmark_bar", false, v)),
            // Opera's own places: speed dial, unsorted bookmarks and so on.
            "custom_root" => all.extend(v.as_object().into_iter().flatten().filter(|(n, v)| *n != "trash" && v.is_object()).map(|(_, v)| ("other", true, v))),
            _ if v.is_object() => all.push(("other", false, v)),
            _ => {}
        }
    }
    all
}

const LOGINS: [&str; 2] = ["Login Data", "Login Data For Account"];
const MARKS: [&str; 2] = ["Bookmarks", "AccountBookmarks"];

/// Copies everything that can be brought over and tells what it is.
pub fn look(data: &Path, id: &str, profile: usize, rules: &Lists) -> io::Result<Value> {
    let browser = browsers().into_iter().find(|b| b.id == id).ok_or_else(|| fail("That browser isn't there any more."))?;
    let (from, _) = profiles(&browser.dir).into_iter().nth(profile).ok_or_else(|| fail("That profile isn't there any more."))?;
    cancel(data)?;
    let to = stage(data);
    fs::create_dir_all(&to)?;
    let result = inspect(&browser, &from, &to, rules);
    if result.is_err() {
        let _ = cancel(data);
    }
    result
}

fn inspect(browser: &Browser, from: &Path, to: &Path, rules: &Lists) -> io::Result<Value> {
    let state = read(&browser.dir.join("Local State")).unwrap_or_default();
    let key = state["os_crypt"]["encrypted_key"].as_str().unwrap_or("").to_string();
    let prefs = read(&from.join("Preferences")).unwrap_or_default();
    let secure = read(&from.join("Secure Preferences")).unwrap_or_default();
    let mut found = Map::new();
    // Known dangerous sites: where they turn up.
    let mut danger: BTreeMap<String, BTreeMap<&str, i64>> = BTreeMap::new();
    let mut note = |url_host: &str, place: &'static str| {
        if !url_host.is_empty() && rules.why(url_host) == "danger" {
            *danger.entry(url_host.to_string()).or_default().entry(place).or_default() += 1;
        }
    };
    let (mut code, mut programs) = (Vec::new(), Vec::new());

    let mut count = 0;
    for name in MARKS {
        if !copy(&from.join(name), &to.join(name))? {
            continue;
        }
        let file = read(&to.join(name)).unwrap_or_default();
        for (_, _, root) in places(&file) {
            walk(root, &mut |n| {
                let Some(url) = n["url"].as_str() else { return };
                count += 1;
                note(&host(url), "bookmarks");
                let (title, lower) = (n["name"].as_str().unwrap_or(""), url.trim().to_ascii_lowercase());
                if ["javascript:", "data:", "vbscript:"].iter().any(|s| lower.starts_with(s)) {
                    code.push(json!({ "title": title, "url": url }));
                } else if PROGRAMS.iter().any(|p| lower.split(['?', '#']).next().unwrap_or("").ends_with(p)) && lower.matches('/').count() > 2 {
                    programs.push(json!({ "title": title, "url": url }));
                }
            });
        }
    }
    if count > 0 {
        found.insert("bookmarks".into(), json!({ "count": count }));
    }

    if copy(&from.join("History"), &to.join("History"))? {
        let db = Db::open(&to.join("History"))?;
        let mut n = 0;
        db.each("SELECT url FROM urls", &[], |r| {
            n += 1;
            note(&host(r[0].text()), "history");
        })?;
        if n > 0 {
            found.insert("history".into(), json!({ "count": n }));
        }
    }

    let opens = browser_key(&key).is_some();
    // Counts what Rook may read and what is sealed for the other browser alone.
    let secrets = |db: &Db, table: &str, column: &str, only: &str| -> io::Result<Value> {
        let all = db.one(&format!("SELECT count(*) FROM {table} WHERE {only}"))?;
        let plain = db.one(&format!("SELECT count(*) FROM {table} WHERE {only} AND length({column}) = 0"))?;
        let old = db.one(&format!("SELECT count(*) FROM {table} WHERE {only} AND substr(CAST({column} AS BLOB), 1, 3) = CAST('v10' AS BLOB)"))?;
        let ours = if opens { old } else { 0 } + if table == "cookies" { plain } else { 0 };
        Ok(json!({ "count": ours, "sealed": all - ours }))
    };

    let jar = ["Network/Cookies", "Cookies"].iter().map(|n| from.join(n)).find(|p| p.is_file());
    if let Some(jar) = jar {
        match copy(&jar, &to.join("Cookies")) {
            Ok(_) => {
                let db = Db::open(&to.join("Cookies"))?;
                db.each("SELECT DISTINCT host_key FROM cookies", &[], |r| note(r[0].text().trim_start_matches('.'), "cookies"))?;
                found.insert("cookies".into(), secrets(&db, "cookies", "encrypted_value", "1")?);
            }
            Err(_) => {
                let _ = fs::remove_file(to.join("Cookies"));
                found.insert("cookies".into(), json!({ "count": 0, "sealed": 0, "open": true }));
            }
        }
    }

    let (mut ours, mut sealed) = (0, 0);
    for name in LOGINS {
        if copy(&from.join(name), &to.join(name))? {
            let db = Db::open(&to.join(name))?;
            db.each("SELECT origin_url FROM logins WHERE blacklisted_by_user = 0", &[], |r| note(&host(r[0].text()), "passwords"))?;
            let v = secrets(&db, "logins", "password_value", "blacklisted_by_user = 0")?;
            (ours, sealed) = (ours + v["count"].as_i64().unwrap_or(0), sealed + v["sealed"].as_i64().unwrap_or(0));
        }
    }
    if ours + sealed > 0 {
        found.insert("passwords".into(), json!({ "count": ours, "sealed": sealed }));
    }

    if copy(&from.join("Web Data"), &to.join("Web Data"))? {
        let db = Db::open(&to.join("Web Data"))?;
        for (kind, table) in [("forms", "autofill"), ("addresses", "addresses")] {
            let n = db.one(&format!("SELECT count(*) FROM {table}")).unwrap_or(0);
            if n > 0 {
                found.insert(kind.into(), json!({ "count": n }));
            }
        }
        let cards = secrets(&db, "credit_cards", "card_number_encrypted", "1").unwrap_or_default();
        if cards["count"].as_i64().unwrap_or(0) + cards["sealed"].as_i64().unwrap_or(0) > 0 {
            found.insert("cards".into(), cards);
        }
    }

    let kept = preferences(&prefs);
    if !kept.is_empty() {
        found.insert("settings".into(), json!({ "count": kept.len(), "names": kept.iter().map(|k| k.0).collect::<Vec<_>>() }));
    }
    write(&to.join("source.json"), json!({ "name": browser.name, "key": key, "settings": kept.into_iter().map(|(_, p, v)| json!([p, v])).collect::<Vec<_>>() }).to_string().as_bytes())?;

    // Settings another program may have changed. They are never brought over.
    let mut odd = Vec::new();
    for v in [&prefs, &secure] {
        let pages = v["session"]["startup_urls"].as_array().into_iter().flatten().chain([&v["homepage"]]).filter_map(Value::as_str);
        odd.extend(pages.filter(|u| rules.why(&host(u)) == "danger").map(|u| json!({ "kind": "start", "url": u })));
        if let Some(mode) = v["proxy"]["mode"].as_str().filter(|m| ["fixed_servers", "pac_script"].contains(m)) {
            let to = v["proxy"]["server"].as_str().or(v["proxy"]["pac_url"].as_str()).unwrap_or(mode);
            odd.push(json!({ "kind": "proxy", "url": to }));
        }
    }
    Ok(json!({
        "name": browser.name,
        "found": found,
        "sites": danger.into_iter().map(|(host, places)| json!({ "host": host, "places": places })).collect::<Vec<_>>(),
        "code": code,
        "programs": programs,
        "settings": odd,
        "extensions": extensions(from, &prefs, &secure),
    }))
}

/// Preferences that mean the same in every browser of this family: (name, path, value).
fn preferences(prefs: &Value) -> Vec<(&'static str, &'static str, Value)> {
    let zoom = prefs["partition"]["per_host_zoom_levels"].as_object().and_then(|m| m.values().find(|v| v.as_object().is_some_and(|o| !o.is_empty())));
    let folder = prefs["download"]["default_directory"].as_str().filter(|d| Path::new(d).is_dir());
    let size = &prefs["webkit"]["webprefs"]["default_font_size"];
    let bar = &prefs["bookmark_bar"]["show_on_all_tabs"];
    let ask = &prefs["download"]["prompt_for_download"];
    let words = prefs["spellcheck"]["dictionaries"].as_array().filter(|a| !a.is_empty());
    [
        ("Bookmarks bar", "bookmark_bar.show_on_all_tabs", bar.is_boolean().then(|| bar.clone())),
        ("Zoom for each site", "partition.per_host_zoom_levels.x", zoom.cloned()),
        ("Text size", "webkit.webprefs.default_font_size", size.is_number().then(|| size.clone())),
        ("Download folder", "download.default_directory", folder.map(|d| json!(d))),
        ("Ask where to save", "download.prompt_for_download", ask.is_boolean().then(|| ask.clone())),
        ("Spelling languages", "spellcheck.dictionaries", words.map(|a| json!(a))),
    ]
    .into_iter()
    .filter_map(|(n, p, v)| Some((n, p, v?)))
    .collect()
}

/// What is installed, read from each extension's own description. None of it is copied or run.
fn extensions(from: &Path, prefs: &Value, secure: &Value) -> Vec<Value> {
    let mut all = Vec::new();
    let mut seen = HashSet::new();
    for (id, e) in [secure, prefs].into_iter().flat_map(|v| v["extensions"]["settings"].as_object().into_iter().flatten()) {
        // 5 and 10 are parts of the browser itself.
        let place = e["location"].as_i64().unwrap_or(0);
        if [0, 5, 10].contains(&place) || !seen.insert(id.clone()) {
            continue;
        }
        let Some(path) = e["path"].as_str() else { continue };
        let dir = if Path::new(path).is_absolute() { PathBuf::from(path) } else { from.join("Extensions").join(path) };
        let m = read(&dir.join("manifest.json")).unwrap_or_default();
        if !m.is_object() || m["theme"].is_object() || m["app"].is_object() {
            continue;
        }
        let list = |k: &str| m[k].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect::<Vec<_>>();
        let scripts = m["content_scripts"].as_array().into_iter().flatten().flat_map(|c| c["matches"].as_array().into_iter().flatten()).filter_map(Value::as_str);
        let mut may: BTreeSet<String> = list("permissions").into_iter().chain(list("host_permissions")).collect();
        may.extend(scripts.map(String::from));
        all.push(json!({ "id": id, "name": extension_name(&dir, &m), "store": e["from_webstore"] == json!(true), "may": may }));
    }
    all.sort_by_key(|e| (e["store"].as_bool(), e["name"].as_str().map(str::to_lowercase)));
    all
}

fn extension_name(dir: &Path, m: &Value) -> String {
    let name = m["name"].as_str().unwrap_or("No name");
    let Some(key) = name.strip_prefix("__MSG_").and_then(|n| n.strip_suffix("__")) else { return name.into() };
    let language = m["default_locale"].as_str().unwrap_or("en");
    let texts = fs::read_to_string(dir.join("_locales").join(language).join("messages.json")).unwrap_or_default();
    let texts: Value = serde_json::from_str(texts.trim_start_matches('\u{feff}')).unwrap_or_default();
    let found = texts.as_object().and_then(|t| t.iter().find(|(k, _)| k.eq_ignore_ascii_case(key))).and_then(|(_, v)| v["message"].as_str());
    found.unwrap_or(key).to_string()
}

pub const KINDS: [&str; 8] = ["bookmarks", "history", "cookies", "passwords", "forms", "addresses", "cards", "settings"];

/// Writes down what you chose. It happens at the next start.
pub fn plan(data: &Path, kinds: &[String], skip: &[String]) -> io::Result<()> {
    if !stage(data).is_dir() {
        return Err(fail("There is nothing to import. Choose a browser again."));
    }
    write(&stage(data).join("plan.json"), json!({ "kinds": kinds, "skip": skip }).to_string().as_bytes())
}

// Passwords from a file the other browser wrote

/// A password file made in the last hour, in one of the usual folders.
pub fn password_file() -> Option<(PathBuf, usize)> {
    let home = base("USERPROFILE");
    let mut newest: Option<(SystemTime, PathBuf, usize)> = None;
    for dir in ["Downloads", "Documents", "Desktop", "OneDrive/Documents", "OneDrive/Desktop"] {
        for e in fs::read_dir(home.join(dir)).into_iter().flatten().flatten() {
            let path = e.path();
            let Ok(time) = e.metadata().and_then(|m| m.modified()) else { continue };
            let fresh = time.elapsed().is_ok_and(|a| a < Duration::from_secs(3600));
            if !fresh || !path.extension().is_some_and(|x| x.eq_ignore_ascii_case("csv")) || newest.as_ref().is_some_and(|n| n.0 > time) {
                continue;
            }
            let n = fs::read_to_string(&path).ok().and_then(|t| passwords(&t)).map_or(0, |p| p.len());
            if n > 0 {
                newest = Some((time, path, n));
            }
        }
    }
    newest.map(|(_, p, n)| (p, n))
}

/// (address, name, password) for each line. Nothing if this isn't a password file.
fn passwords(text: &str) -> Option<Vec<[String; 3]>> {
    let mut lines = csv(text.trim_start_matches('\u{feff}')).into_iter();
    let head: Vec<String> = lines.next()?.iter().map(|h| h.trim().to_lowercase()).collect();
    let at = |names: &[&str]| head.iter().position(|h| names.contains(&h.as_str()));
    let (url, user, pass) = (at(&["url", "login_uri", "website"])?, at(&["username", "login_username"])?, at(&["password", "login_password"])?);
    let get = |l: &[String], i: usize| l.get(i).cloned().unwrap_or_default();
    Some(lines.map(|l| [get(&l, url), get(&l, user), get(&l, pass)]).filter(|[u, _, p]| u.contains("://") && !p.is_empty()).collect())
}

fn csv(text: &str) -> Vec<Vec<String>> {
    let (mut all, mut line, mut cell, mut quoted) = (Vec::new(), Vec::new(), String::new(), false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => cell.extend(chars.next()),
            '"' => quoted = !quoted,
            ',' if !quoted => line.push(std::mem::take(&mut cell)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                line.push(std::mem::take(&mut cell));
                all.push(std::mem::take(&mut line));
            }
            _ => cell.push(c),
        }
    }
    if !cell.is_empty() || !line.is_empty() {
        line.push(cell);
        all.push(line);
    }
    all
}

/// Takes the passwords into Rook's folder, sealed with your Windows account.
pub fn take_passwords(data: &Path, file: &Path) -> io::Result<()> {
    let all = passwords(&fs::read_to_string(file)?).ok_or_else(|| fail("That file holds no passwords."))?;
    fs::create_dir_all(stage(data))?;
    write(&stage(data).join("passwords.bin"), &windows_seal(json!(all).to_string().as_bytes(), PURPOSE, false)?)
}

// The second step

pub fn result_file(data: &Path) -> PathBuf {
    data.join("import-result.json")
}

/// Moves what was chosen into Rook. Only while the engine is closed. A part that fails doesn't stop the others.
pub fn apply(data: &Path, profile: &Path, key: Option<[u8; 32]>) -> io::Result<()> {
    let dir = stage(data);
    let plan = read(&dir.join("plan.json"))?;
    let Some(kinds) = plan["kinds"].as_array() else { return Ok(()) };
    let source = read(&dir.join("source.json"))?;
    let skip: HashSet<&str> = plan["skip"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let work = Work { dir: &dir, profile, key, from: source["key"].as_str().and_then(browser_key), name: source["name"].as_str().unwrap_or("another browser"), skip };
    let (mut done, mut problems) = (Map::new(), Map::new());
    for kind in kinds.iter().filter_map(Value::as_str) {
        let r = match kind {
            "bookmarks" => work.bookmarks(),
            "history" => work.history(),
            "cookies" => work.cookies(),
            "passwords" => work.passwords(),
            "forms" => work.table("Web Data", "autofill"),
            "addresses" => work.addresses(),
            "cards" => work.cards(),
            "settings" => work.settings(&source["settings"]),
            _ => continue,
        };
        match r {
            Ok(n) => done.insert(kind.into(), json!(n)),
            Err(e) => problems.insert(kind.into(), json!(e.to_string())),
        };
    }
    if dir.join("passwords.bin").exists() {
        match work.password_list() {
            Ok(n) => done.insert("passwords".into(), json!(n + done.get("passwords").and_then(Value::as_i64).unwrap_or(0))),
            Err(e) => problems.insert("passwords".into(), json!(e.to_string())),
        };
    }
    write(&result_file(data), json!({ "name": work.name, "done": done, "problems": problems, "skipped": work.skip.len() }).to_string().as_bytes())?;
    cancel(data)
}

struct Work<'a> {
    dir: &'a Path,
    profile: &'a Path,
    /// Rook's key, and the other browser's.
    key: Option<[u8; 32]>,
    from: Option<[u8; 32]>,
    name: &'a str,
    /// "site:<host>" and "bookmark:<address>".
    skip: HashSet<&'a str>,
}

impl Work<'_> {
    fn skips(&self, host: &str) -> bool {
        !host.is_empty() && self.skip.contains(format!("site:{host}").as_str())
    }
    fn seal(&self, secret: &[u8]) -> io::Result<Vec<u8>> {
        self.key.as_ref().and_then(|k| browser_seal(k, secret)).ok_or_else(|| fail("Rook has no key for your sign-ins yet. Try again after using Rook for a minute."))
    }

    /// Opens one of Rook's databases with the copy next to it as `old`.
    fn both(&self, name: &str, copy: &str) -> io::Result<Db> {
        let db = Db::open(&self.profile.join(name))?;
        db.run("ATTACH ? AS old", &[self.dir.join(copy).to_string_lossy().as_ref().into()])?;
        Ok(db)
    }

    /// Adds the rows Rook doesn't have yet, using the columns both sides know.
    fn add(&self, db: &Db, table: &str, leave: &[&str], new: &str) -> io::Result<i64> {
        let theirs = db.columns("old", table)?;
        let shared: Vec<String> = db.columns("main", table)?.into_iter().filter(|c| theirs.contains(c) && !leave.contains(&c.as_str())).collect();
        if shared.is_empty() {
            return Ok(0);
        }
        let all = shared.join(", ");
        db.run(&format!("INSERT OR IGNORE INTO main.{table} ({all}) SELECT {all} FROM old.{table} AS o WHERE {new}"), &[])
    }

    fn table(&self, file: &str, table: &str) -> io::Result<i64> {
        let db = self.both(file, file)?;
        db.together(|| self.add(&db, table, &[], "1"))
    }

    fn addresses(&self) -> io::Result<i64> {
        let db = self.both("Web Data", "Web Data")?;
        db.together(|| {
            self.add(&db, "address_type_tokens", &[], "o.guid NOT IN (SELECT guid FROM main.addresses)")?;
            self.add(&db, "addresses", &[], "o.guid NOT IN (SELECT guid FROM main.addresses)")
        })
    }

    /// Locks a column of the copy again with Rook's key. Rows that can't be opened are left out.
    fn lock_again(&self, db: &Db, table: &str, column: &str, change: impl Fn(&[Cell], Vec<u8>) -> Option<Vec<u8>>, extra: &str) -> io::Result<()> {
        let from = self.from.as_ref().ok_or_else(|| fail("These are sealed for the other browser."))?;
        for r in db.rows(&format!("SELECT rowid, {column}, {extra} FROM old.{table}"), &[])? {
            let open = browser_open(from, r[1].bytes()).and_then(|s| change(&r[2..], s));
            match open {
                Some(s) => db.run(&format!("UPDATE old.{table} SET {column} = ? WHERE rowid = ?"), &[Cell::Blob(self.seal(&s)?), r[0].clone()])?,
                None => db.run(&format!("DELETE FROM old.{table} WHERE rowid = ?"), &[r[0].clone()])?,
            };
        }
        Ok(())
    }

    fn cards(&self) -> io::Result<i64> {
        let db = self.both("Web Data", "Web Data")?;
        db.together(|| {
            self.lock_again(&db, "credit_cards", "card_number_encrypted", |_, s| Some(s), "guid")?;
            self.add(&db, "credit_cards", &[], "o.guid NOT IN (SELECT guid FROM main.credit_cards)")
        })
    }

    fn passwords(&self) -> io::Result<i64> {
        let mut n = 0;
        for name in LOGINS.iter().filter(|n| self.dir.join(n).is_file()) {
            let db = self.both("Login Data", name)?;
            n += db.together(|| {
                for r in db.rows("SELECT rowid, origin_url FROM old.logins", &[])? {
                    if self.skips(&host(r[1].text())) {
                        db.run("DELETE FROM old.logins WHERE rowid = ?", &[r[0].clone()])?;
                    }
                }
                // Sites you told the browser never to save a password for.
                self.add(&db, "logins", &["id"], "o.blacklisted_by_user = 1")?;
                db.run("DELETE FROM old.logins WHERE blacklisted_by_user = 1", &[])?;
                self.lock_again(&db, "logins", "password_value", |_, s| Some(s), "id")?;
                self.add(&db, "logins", &["id"], "1")
            })?;
        }
        Ok(n)
    }

    /// The passwords taken from a file.
    fn password_list(&self) -> io::Result<i64> {
        let all: Vec<[String; 3]> = serde_json::from_slice(&windows_seal(&fs::read(self.dir.join("passwords.bin"))?, PURPOSE, true)?)?;
        let db = Db::open(&self.profile.join("Login Data"))?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_micros() as i64) + SINCE_1601;
        db.together(|| {
            let mut n = 0;
            for [url, user, pass] in &all {
                let (kind, rest) = url.split_once("://").unwrap_or(("", ""));
                let site = rest.split(['/', '?', '#']).next().unwrap_or("").rsplit('@').next().unwrap_or("");
                // Apps are saved under their whole address, sites under the first part of it.
                let realm = if kind.starts_with("http") { format!("{kind}://{site}/") } else { url.clone() };
                let known = db.rows("SELECT 1 FROM logins WHERE signon_realm = ? AND username_value = ? AND blacklisted_by_user = 0", &[realm.as_str().into(), user.as_str().into()])?;
                if !known.is_empty() {
                    continue;
                }
                n += db.run(
                    "INSERT OR IGNORE INTO logins (origin_url, action_url, username_element, username_value, password_element, password_value, submit_element, signon_realm, \
                     date_created, blacklisted_by_user, scheme, password_type, times_used, form_data, display_name, icon_url, federation_url, skip_zero_click, \
                     generation_upload_status, possible_username_pairs, moving_blocked_for, date_password_modified) \
                     VALUES (?, '', '', ?, '', ?, '', ?, ?, 0, 0, 0, 0, x'', '', '', '', 0, 0, x'', x'', ?)",
                    &[url.as_str().into(), user.as_str().into(), Cell::Blob(self.seal(pass.as_bytes())?), realm.as_str().into(), now.into(), now.into()],
                )?;
            }
            Ok(n)
        })
    }

    fn cookies(&self) -> io::Result<i64> {
        let db = self.both("Network/Cookies", "Cookies")?;
        // From this version on, a cookie's secret starts with a fingerprint of its site.
        const MARKED: i64 = 24;
        let version = |place: &str| db.one(&format!("SELECT value FROM {place}.meta WHERE key = 'version'"));
        let (ours, theirs) = (version("main")? >= MARKED, version("old")? >= MARKED);
        db.together(|| {
            for r in db.rows("SELECT DISTINCT host_key FROM old.cookies", &[])? {
                if self.skips(r[0].text().trim_start_matches('.')) {
                    db.run("DELETE FROM old.cookies WHERE host_key = ?", &[r[0].clone()])?;
                }
            }
            for r in db.rows("SELECT rowid, value, encrypted_value, host_key FROM old.cookies", &[])? {
                let mark = crypt::sha256(r[3].text().as_bytes());
                // Very old entries were stored as they are.
                let secret = if r[2].bytes().is_empty() {
                    Some(r[1].bytes().to_vec())
                } else {
                    let s = self.from.as_ref().and_then(|k| browser_open(k, r[2].bytes()));
                    s.and_then(|s| if theirs { s.strip_prefix(&mark).map(<[u8]>::to_vec) } else { Some(s) })
                };
                match secret {
                    Some(s) => {
                        let s = if ours { [&mark[..], &s].concat() } else { s };
                        db.run("UPDATE old.cookies SET value = '', encrypted_value = ? WHERE rowid = ?", &[Cell::Blob(self.seal(&s)?), r[0].clone()])?
                    }
                    None => db.run("DELETE FROM old.cookies WHERE rowid = ?", &[r[0].clone()])?,
                };
            }
            self.add(&db, "cookies", &[], "1")
        })
    }

    fn history(&self) -> io::Result<i64> {
        let db = self.both("History", "History")?;
        db.together(|| {
            for r in db.rows("SELECT id, url FROM old.urls", &[])? {
                if self.skips(&host(r[1].text())) {
                    db.run("DELETE FROM old.visits WHERE url = ?", &[r[0].clone()])?;
                    db.run("DELETE FROM old.urls WHERE id = ?", &[r[0].clone()])?;
                }
            }
            db.run("CREATE TEMP TABLE pages (old INTEGER PRIMARY KEY, new INTEGER)", &[])?;
            db.run("CREATE TEMP TABLE known (url TEXT PRIMARY KEY, id INTEGER)", &[])?;
            db.run("INSERT OR IGNORE INTO known SELECT url, id FROM main.urls", &[])?;
            db.run(
                "INSERT INTO main.urls (url, title, visit_count, typed_count, last_visit_time, hidden) \
                 SELECT url, title, visit_count, typed_count, last_visit_time, hidden FROM old.urls WHERE url NOT IN (SELECT url FROM known)",
                &[],
            )?;
            db.run("INSERT OR IGNORE INTO known SELECT url, id FROM main.urls", &[])?;
            db.run("INSERT INTO pages SELECT o.id, k.id FROM old.urls o JOIN known k ON k.url = o.url", &[])?;
            db.run(
                "INSERT INTO main.visits (url, visit_time, from_visit, transition, segment_id, visit_duration) \
                 SELECT p.new, v.visit_time, 0, v.transition, 0, v.visit_duration FROM old.visits v JOIN pages p ON p.old = v.url \
                 WHERE NOT EXISTS (SELECT 1 FROM main.visits m WHERE m.url = p.new AND m.visit_time = v.visit_time)",
                &[],
            )?;
            // Which page led to which.
            db.run("CREATE TEMP TABLE steps (old INTEGER PRIMARY KEY, new INTEGER UNIQUE)", &[])?;
            db.run(
                "INSERT OR IGNORE INTO steps SELECT v.id, m.id FROM old.visits v JOIN pages p ON p.old = v.url \
                 JOIN main.visits m ON m.url = p.new AND m.visit_time = v.visit_time",
                &[],
            )?;
            db.run(
                "UPDATE main.visits SET from_visit = (SELECT coalesce(max(b.new), 0) FROM steps a JOIN old.visits v ON v.id = a.old \
                 JOIN steps b ON b.old = v.from_visit WHERE a.new = visits.id) WHERE from_visit = 0 AND id IN (SELECT new FROM steps)",
                &[],
            )?;
            // Pages both browsers knew get their numbers from all visits.
            db.run(
                "UPDATE main.urls SET visit_count = max(visit_count, (SELECT count(*) FROM main.visits v WHERE v.url = urls.id)), \
                 last_visit_time = max(last_visit_time, (SELECT coalesce(max(visit_time), 0) FROM main.visits v WHERE v.url = urls.id)) \
                 WHERE id IN (SELECT new FROM pages)",
                &[],
            )?;
            db.one("SELECT count(*) FROM pages")
        })
    }

    fn settings(&self, list: &Value) -> io::Result<i64> {
        let file = self.profile.join("Preferences");
        let mut p = read(&file)?;
        let mut n = 0;
        for pair in list.as_array().into_iter().flatten() {
            if let Some(path) = pair[0].as_str() {
                set(&mut p, path, pair[1].clone());
                n += 1;
            }
        }
        write(&file, &serde_json::to_vec(&p)?)?;
        Ok(n)
    }

    fn bookmarks(&self) -> io::Result<i64> {
        let file = self.profile.join("Bookmarks");
        let mut ours = read(&file)?;
        if !ours["roots"].is_object() {
            ours = empty_bookmarks();
        }
        let (mut ids, mut guids, mut have) = (0u64, HashSet::new(), HashSet::new());
        for (_, _, root) in places(&ours) {
            walk(root, &mut |n| {
                ids = ids.max(n["id"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0));
                guids.insert(n["guid"].as_str().unwrap_or("").to_string());
                if let Some(u) = n["url"].as_str() {
                    have.insert((u.to_string(), n["name"].as_str().unwrap_or("").to_string()));
                }
            });
        }
        let mut count = 0;
        for name in MARKS {
            let theirs = read(&self.dir.join(name))?;
            for (place, own, root) in places(&theirs) {
                let mut new: Vec<Value> = root["children"].as_array().into_iter().flatten().filter_map(|c| self.take(c, &have)).collect();
                if new.is_empty() {
                    continue;
                }
                let into = ours["roots"][place]["children"].as_array_mut().ok_or_else(|| fail("Rook's bookmarks have an unknown format."))?;
                if own || !into.is_empty() {
                    // Kept apart, so your own order stays as it is.
                    let title = root["name"].as_str().filter(|n| own && !n.is_empty()).map_or(format!("From {}", self.name), String::from);
                    new = vec![json!({ "children": new, "date_added": root["date_added"], "name": title, "type": "folder" })];
                }
                for n in &mut new {
                    number(n, &mut ids, &mut guids, &mut count)?;
                }
                into.append(&mut new);
            }
        }
        if let Some(o) = ours.as_object_mut() {
            o.remove("checksum");
        }
        write(&file, serde_json::to_string_pretty(&ours)?.as_bytes())?;
        Ok(count)
    }

    /// The node without what you skipped and what Rook already has. Folders stay, unless that emptied them.
    fn take(&self, n: &Value, have: &HashSet<(String, String)>) -> Option<Value> {
        if let Some(url) = n["url"].as_str() {
            let known = have.contains(&(url.to_string(), n["name"].as_str().unwrap_or("").to_string()));
            let skip = known || self.skips(&host(url)) || self.skip.contains(format!("bookmark:{url}").as_str());
            return (!skip).then(|| n.clone());
        }
        let before = n["children"].as_array()?;
        let after: Vec<Value> = before.iter().filter_map(|c| self.take(c, have)).collect();
        if after.is_empty() && !before.is_empty() {
            return None;
        }
        let mut n = n.clone();
        n["children"] = json!(after);
        Some(n)
    }
}

/// Gives every node a number and an id of its own.
fn number(n: &mut Value, ids: &mut u64, guids: &mut HashSet<String>, count: &mut i64) -> io::Result<()> {
    *ids += 1;
    n["id"] = json!(ids.to_string());
    let guid = n["guid"].as_str().unwrap_or("").to_string();
    if guid.is_empty() || !guids.insert(guid) {
        let mut b = crypt::random::<16>()?;
        b[6] = b[6] & 0x0f | 0x40;
        b[8] = b[8] & 0x3f | 0x80;
        let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
        n["guid"] = json!(format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]));
    }
    if n["url"].is_string() {
        *count += 1;
    }
    for c in n["children"].as_array_mut().into_iter().flatten() {
        number(c, ids, guids, count)?;
    }
    Ok(())
}

fn empty_bookmarks() -> Value {
    let root = |id: &str, guid: &str, name: &str| json!({ "children": [], "date_added": "0", "guid": guid, "id": id, "name": name, "type": "folder" });
    json!({
        "roots": {
            "bookmark_bar": root("1", "0bc5d13f-2cba-5d74-951f-3f233fe6c908", "Bookmarks bar"),
            "other": root("2", "82b081ec-3dd3-529c-8475-ab6c344590dd", "Other bookmarks"),
            "synced": root("3", "4cf2e351-0e85-532b-bb37-df045d8f8d0f", "Mobile bookmarks"),
        },
        "version": 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_password_files() {
        let text = "name,url,username,password,note\r\nA,https://a.test/login,me,\"p,\"\"1\"\"\",\r\nB,https://b.test/,you,two,\"two\nlines\"\r\nC,,x,y,\r\n";
        assert_eq!(passwords(text).unwrap(), [["https://a.test/login", "me", "p,\"1\""], ["https://b.test/", "you", "two"]]);
        assert!(passwords("date,amount\n1,2\n").is_none());
    }

    #[test]
    fn hosts() {
        assert_eq!(host("https://me@Www.A.test:81/x?y"), "www.a.test");
        assert_eq!(host("javascript:alert(1)"), "");
    }

    #[test]
    fn bookmarks_keep_their_folders() {
        let dir = std::env::temp_dir().join(format!("rook-import-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let theirs = json!({ "roots": {
            "bookmark_bar": { "children": [
                { "type": "url", "name": "One", "url": "https://one.test/", "id": "5", "guid": "g1", "date_added": "13300000000000000" },
                { "type": "folder", "name": "Work", "id": "6", "guid": "g2", "children": [{ "type": "url", "name": "Bad", "url": "https://bad.test/x", "id": "7", "guid": "g3" }, { "type": "url", "name": "Two", "url": "https://two.test/", "id": "8", "guid": "g4" }] },
            ]},
            "custom_root": { "speedDial": { "children": [{ "type": "url", "name": "Dial", "url": "https://dial.test/", "id": "9", "guid": "g5" }] }, "trash": { "children": [{ "type": "url", "name": "Gone", "url": "https://gone.test/" }] } },
        }});
        fs::write(dir.join("Bookmarks"), theirs.to_string()).unwrap();
        let out = dir.join("out");
        fs::create_dir_all(&out).unwrap();
        let work = Work { dir: &dir, profile: &out, key: None, from: None, name: "X", skip: ["site:bad.test"].into() };
        assert_eq!(work.bookmarks().unwrap(), 3);
        let b = read(&out.join("Bookmarks")).unwrap();
        let bar = &b["roots"]["bookmark_bar"]["children"];
        assert_eq!((&bar[0]["date_added"], &bar[1]["name"], &bar[1]["children"][0]["name"]), (&json!("13300000000000000"), &json!("Work"), &json!("Two")));
        assert!(b.to_string().contains("Dial") && !b.to_string().contains("Gone") && !b.to_string().contains("bad.test"));
        assert_eq!(work.bookmarks().unwrap(), 0);
        fs::remove_dir_all(dir).unwrap();
    }
}
