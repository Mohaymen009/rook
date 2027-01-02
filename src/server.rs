//! The dead end for blocked connections, and the small local service behind the toolbar panel.
//! Listens on this PC only. Everything it remembers is in memory.
use crate::settings::{self, Store};
use crate::vault::Vault;
use crate::{data, engine, import, lists, profile, stream, update};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MAX_HEAD: usize = 8192;
const MAX_BODY: usize = 1 << 20;
const MAX_THREADS: usize = 64;
const MAX_HOSTS: usize = 200;

pub struct State {
    pub port: u16,
    pub token: String,
    pub pac: Mutex<String>,
    pub panel_id: String,
    pub blocked: Mutex<Vec<(String, u32)>>,
    pub store: Store,
    /// Not in private windows, which save no sign-ins.
    pub vault: Option<Arc<Vault>>,
    pub engine_pid: AtomicU32,
    pub restart: AtomicBool,
    /// The addresses open in each window, kept only in memory while the browser restarts.
    pub windows: Mutex<Option<Value>>,
    /// The file with exported passwords that was found last.
    pub password_file: Mutex<Option<std::path::PathBuf>>,
}

pub fn serve(listener: TcpListener, state: Arc<State>) {
    let active = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming().flatten() {
        if active.fetch_add(1, SeqCst) >= MAX_THREADS {
            active.fetch_sub(1, SeqCst);
            continue;
        }
        let (state, counter) = (state.clone(), active.clone());
        let started = std::thread::Builder::new().stack_size(256 * 1024).spawn(move || {
            let _ = handle(stream, &state);
            counter.fetch_sub(1, SeqCst);
        });
        if started.is_err() {
            active.fetch_sub(1, SeqCst);
        }
    }
}

fn handle(mut s: TcpStream, state: &Arc<State>) -> std::io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    s.set_write_timeout(Some(Duration::from_secs(5)))?;
    let (mut head, mut buf) = (Vec::new(), [0u8; 1024]);
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = s.read(&mut buf)?;
        if n == 0 || head.len() + n > MAX_HEAD {
            return Ok(());
        }
        head.extend(&buf[..n]);
    }
    let split = head.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(0) + 4;
    let mut sent = head.split_off(split);
    let head = String::from_utf8_lossy(&head).into_owned();
    let length = header(&head, "content-length").parse::<usize>().unwrap_or(0);
    while sent.len() < length.min(MAX_BODY) {
        let n = s.read(&mut buf)?;
        if n == 0 {
            break;
        }
        sent.extend(&buf[..n]);
    }
    let (status, kind, body) = answer(&head, &sent, state);
    if status == HANG_UP {
        return Ok(());
    }
    if status == MOVED {
        return write!(s, "HTTP/1.1 {status}\r\nLocation: {body}\r\nContent-Length: 0\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n");
    }
    write!(
        s,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    s.write_all(body.as_bytes())
}

fn header<'a>(head: &'a str, name: &str) -> &'a str {
    head.lines().filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case(name)).map_or("", |(_, v)| v.trim())
}

type Answer = (&'static str, &'static str, String);
/// The browser reports this as a failed page, and Rook shows its own explanation instead.
const HANG_UP: &str = "";
/// The body of this answer is the address to go to.
const MOVED: &str = "302 Found";
const TEXT: &str = "text/plain; charset=utf-8";

/// Where the engine finds what it asks its services for. It goes straight to the source, with no
/// company in between.
fn service(target: &str) -> Option<String> {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if query.contains(|c: char| c.is_ascii_control()) {
        return None;
    }
    if path == "/ext/" {
        return Some(format!("https://clients2.google.com/service/update2/crx?{query}"));
    }
    if path == "/bangs.json" {
        return Some("https://raw.githubusercontent.com/imputnet/helium-services/main/svc/bangs/bangs.json".into());
    }
    let name = path.strip_prefix("/dict/")?;
    let plain = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    plain.then(|| format!("https://redirector.gvt1.com/edgedl/chrome/dict/{name}"))
}

fn answer(head: &str, body: &[u8], state: &Arc<State>) -> Answer {
    let mut words = head.split_whitespace();
    let (method, target) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    let blocked = if method == "CONNECT" { Some(target) } else { target.strip_prefix("http://") };
    if let Some(rest) = blocked {
        let host = rest.split(['/', ':', '?']).next().unwrap_or("").to_ascii_lowercase();
        state.record(&host);
        return (if method == "CONNECT" { "403 Blocked" } else { HANG_UP }, TEXT, String::new());
    }
    let missing = ("404 Not Found", TEXT, String::new());
    // A website that points its own name at this PC would send its own name here.
    if header(head, "host") != format!("127.0.0.1:{}", state.port) {
        return missing;
    }
    if let Some(to) = service(target).filter(|_| method == "GET" && matches!(header(head, "sec-fetch-site"), "" | "none")) {
        return (MOVED, TEXT, to);
    }
    let Some(path) = target.strip_prefix('/').and_then(|t| t.strip_prefix(state.token.as_str())) else { return missing };
    if method == "GET" && path == "/pac" {
        return ("200 OK", "application/x-ns-proxy-autoconfig", state.pac.lock().unwrap().clone());
    }
    if method == "GET" && path == "/state" {
        return ("200 OK", JSON, state.to_json());
    }
    if method == "GET" && path == "/settings" {
        return reply(state.store.report().map(|mut r| {
            r["scanner"] = json!(engine::has_scanner());
            r["default"] = json!(crate::shell::is_default());
            r["listed"] = json!(crate::shell::listed().is_some());
            r["locked"] = json!(state.vault.as_ref().is_some_and(|v| v.locked()));
            r
        }));
    }
    if method != "POST" || header(head, "origin") != format!("chrome-extension://{}", state.panel_id) {
        return missing;
    }
    let sent: Value = serde_json::from_slice(body).unwrap_or_default();
    if path == "/sites" {
        return reply(crate::rules().map(|l| {
            let hosts = sent["hosts"].as_array().into_iter().flatten().filter_map(Value::as_str);
            hosts.map(|h| (h.to_string(), l.why(h))).filter(|(_, why)| !why.is_empty()).map(|(h, why)| (h, json!(why))).collect()
        }));
    }
    if path == "/reopen" {
        return reply(Ok(state.windows.lock().unwrap().take().unwrap_or(json!([]))));
    }
    let list = |name: &str| sent[name].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect::<Vec<_>>();
    match path {
        "/import/find" => return reply(Ok(import::find())),
        "/import/look" => {
            let (id, profile) = (sent["id"].as_str().unwrap_or(""), sent["profile"].as_u64().unwrap_or(0) as usize);
            return reply(crate::rules().and_then(|rules| import::look(&data(), id, profile, &rules)));
        }
        "/import/result" => return reply(profile::read(&import::result_file(&data()))),
        "/import/file" => {
            let file = import::password_file();
            *state.password_file.lock().unwrap() = file.as_ref().map(|f| f.0.clone());
            return reply(Ok(file.map_or(Value::Null, |(p, n)| json!({ "file": p, "count": n }))));
        }
        _ => {}
    }
    if path == "/inspect" {
        return reply(inspect(&sent));
    }
    let result = match path {
        "/restart" => {
            *state.windows.lock().unwrap() = sent.get("windows").cloned();
            crate::restart(state)
        }
        "/settings" => match sent.as_object().filter(|m| settings::valid(m)) {
            Some(changes) => state.store.change(changes),
            None => return missing,
        },
        "/lock" => match (&state.vault, sent["old"].as_str(), sent["new"].as_str()) {
            (Some(v), Some(old), Some(new)) => v.set_password(old, new),
            _ => return missing,
        },
        "/import/plan" if list("kinds").iter().all(|k| import::KINDS.contains(&k.as_str())) => import::plan(&data(), &list("kinds"), &list("skip")),
        "/import/cancel" => import::cancel(&data()),
        "/import/seen" => std::fs::remove_file(import::result_file(&data())),
        // Only ever the file that `/import/file` found.
        "/import/file/take" | "/import/file/delete" => match &*state.password_file.lock().unwrap() {
            Some(file) if path.ends_with("take") => import::take_passwords(&data(), file),
            Some(file) => std::fs::remove_file(file),
            None => return missing,
        },
        // Only from the button on the settings page, never by itself.
        "/default" => std::env::current_exe().and_then(|me| crate::shell::list_as_browser(&me)).map(|_| crate::shell::choose_default()),
        "/default/off" => Ok(crate::shell::unlist_as_browser()),
        "/open/private" => crate::open_self(&["private"]),
        "/open/tor" => crate::open_self(&["tor"]),
        "/stream/get" => {
            stream::start_get();
            Ok(())
        }
        "/stream/open" => match sent["url"].as_str().filter(|u| stream::is_address(u)) {
            Some(url) => crate::open_self(&["stream", url]),
            None => return missing,
        },
        "/stream/remove" => stream::remove(),
        "/update" => {
            update::ask(&state.store);
            Ok(())
        }
        "/update/install" if !update::is_ready() => Err(crate::fail("There is no update to install.")),
        "/update/install" if crate::others_open() => Err(crate::fail("Close your private and streaming windows first.")),
        "/update/install" => {
            *state.windows.lock().unwrap() = sent.get("windows").cloned();
            crate::restart(state)
        }
        _ => match path.rsplit_once('/') {
            Some(("/allow", host)) if lists::is_address(host) => crate::allow_host(host),
            Some(("/choose", name)) if settings::CHOICES.contains(&name) => state.store.choose(name),
            _ => return missing,
        },
    };
    match result {
        Ok(()) => ("200 OK", TEXT, String::new()),
        Err(e) => ("500 Failed", TEXT, e.to_string()),
    }
}

const JSON: &str = "application/json";

fn reply(r: std::io::Result<Value>) -> Answer {
    match r {
        Ok(v) => ("200 OK", JSON, v.to_string()),
        Err(e) => ("500 Failed", TEXT, e.to_string()),
    }
}

/// What can be said about a download: whether its address is on the malware list, and who signed it.
fn inspect(sent: &Value) -> std::io::Result<Value> {
    let mut danger = false;
    for url in sent["urls"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        danger |= engine::is_dangerous_file(url)?;
    }
    let file = sent["file"].as_str().map(Path::new).filter(|f| f.is_absolute() && f.is_file());
    let signer = file.map(engine::signer).transpose()?;
    Ok(json!({ "danger": danger, "checked": signer.is_some(), "signer": signer.flatten() }))
}

impl State {
    fn record(&self, host: &str) {
        if !lists::is_address(host) {
            return;
        }
        let mut b = self.blocked.lock().unwrap();
        let count = match b.iter().position(|(h, _)| h == host) {
            Some(i) => b.remove(i).1,
            None => 0,
        };
        b.insert(0, (host.into(), count.saturating_add(1)));
        b.truncate(MAX_HOSTS);
    }

    fn to_json(&self) -> String {
        let info = engine::info();
        json!({
            "blocked": *self.blocked.lock().unwrap(),
            "on": { "bookmarks": self.store.on("bookmarks"), "downloads": self.store.on("downloads"), "extensions": self.store.on("extensions"), "popupNotice": self.store.on("popupNotice"), "streaming": self.store.on("streaming") },
            "stream": stream::state(),
            "choice": self.store.report().map_or(Value::Null, |mut r| r["choice"].take()),
            "version": env!("CARGO_PKG_VERSION"),
            "source": env!("CARGO_PKG_REPOSITORY"),
            "engine": info.version,
            "engineDays": info.age_days(),
            "update": update::state(),
        })
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> Arc<State> {
        Arc::new(State {
            port: 5000,
            token: "tok".into(),
            pac: Mutex::new("PAC".into()),
            store: Store::new(Path::new("C:/no-such-rook-folder")),
            vault: None,
            engine_pid: Default::default(),
            restart: Default::default(),
            windows: Default::default(),
            password_file: Default::default(),
            panel_id: "abc".into(),
            blocked: Mutex::default(),
        })
    }
    fn status(head: &str) -> &'static str {
        answer(head, b"", &state()).0
    }

    #[test]
    fn only_the_engine_gets_answers() {
        assert_eq!(status("GET /tok/pac HTTP/1.1\r\nHost: 127.0.0.1:5000\r\n\r\n"), "200 OK");
        assert_eq!(status("GET /tok/pac HTTP/1.1\r\nHost: evil.test\r\n\r\n"), "404 Not Found");
        assert_eq!(status("GET /bad/pac HTTP/1.1\r\nHost: 127.0.0.1:5000\r\n\r\n"), "404 Not Found");
        assert_eq!(status("POST /tok/update HTTP/1.1\r\nHost: 127.0.0.1:5000\r\n\r\n"), "404 Not Found");
        assert_eq!(status("POST /tok/update HTTP/1.1\r\nHost: 127.0.0.1:5000\r\nOrigin: https://evil.test\r\n\r\n"), "404 Not Found");
    }

    #[test]
    fn services_lead_to_their_source() {
        assert_eq!(service("/ext/?x=id%3Dabc").unwrap(), "https://clients2.google.com/service/update2/crx?x=id%3Dabc");
        assert_eq!(service("/dict/en-US-10-1.bdic").unwrap(), "https://redirector.gvt1.com/edgedl/chrome/dict/en-US-10-1.bdic");
        assert!(service("/dict/../x").is_none() && service("/dict/").is_none() && service("/other").is_none());
        assert_eq!(status("GET /dict/a.bdic HTTP/1.1\r\nHost: 127.0.0.1:5000\r\n\r\n"), MOVED);
        assert_eq!(status("GET /dict/a.bdic HTTP/1.1\r\nHost: 127.0.0.1:5000\r\nSec-Fetch-Site: cross-site\r\n\r\n"), "404 Not Found");
    }

    #[test]
    fn settings_need_the_panel_and_known_values() {
        let post = |path: &str, origin: &str, body: &str| {
            answer(&format!("POST /tok{path} HTTP/1.1\r\nHost: 127.0.0.1:5000\r\nOrigin: {origin}\r\n\r\n"), body.as_bytes(), &state()).0
        };
        let panel = "chrome-extension://abc";
        assert_eq!(post("/settings", "https://evil.test", r#"{"danger":false}"#), "404 Not Found");
        assert_eq!(post("/settings", panel, r#"{"proxy":"evil"}"#), "404 Not Found");
        assert_eq!(post("/choose/anything", panel, ""), "404 Not Found");
        assert_eq!(post("/stream/open", panel, r#"{"url":"https://a.test/ --no-sandbox"}"#), "404 Not Found");
        assert_eq!(post("/stream/open", "https://evil.test", r#"{"url":"https://a.test/"}"#), "404 Not Found");
        assert_eq!(post("/restart", panel, ""), "500 Failed");
        assert_eq!(post("/update/install", "https://evil.test", "{}"), "404 Not Found");
        assert_eq!(post("/update/install", panel, "{}"), "500 Failed");
        assert_eq!(post("/settings", panel, r#"{"updates":"never"}"#), "404 Not Found");
        assert_eq!(post("/lock", "https://evil.test", r#"{"old":"","new":"x"}"#), "404 Not Found");
    }

    #[test]
    fn counts_blocked_hosts() {
        let s = state();
        for _ in 0..3 {
            assert_eq!(answer("CONNECT ads.test:443 HTTP/1.1\r\n\r\n", b"", &s).0, "403 Blocked");
        }
        assert_eq!(answer("GET http://old.test/x HTTP/1.1\r\n\r\n", b"", &s).0, HANG_UP);
        assert_eq!(*s.blocked.lock().unwrap(), vec![("old.test".into(), 1), ("ads.test".into(), 3)]);
    }
}
