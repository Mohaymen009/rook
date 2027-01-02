//! Looks for a new version of Rook or of its engine on GitHub, gets it and says so. Nothing is put in place while
//! the browser is open: that happens when you restart it from the message, or the next time you open it.
use crate::{data, engine, fail, settings::Store};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::Duration;
use std::{fs, io, thread};

const ROOK: &str = "https://api.github.com/repos/Mohaymen009/rook/releases/latest";
const ENGINE: &str = "https://api.github.com/repos/imputnet/helium-windows/releases/latest";
/// A little under a day, so that it also happens for someone who opens Rook at the same time every day.
const EVERY: u64 = 20 * 3600;

#[derive(Clone, Debug, PartialEq)]
struct New {
    /// Otherwise only its engine. Security fixes of the engine often come sooner than a new Rook.
    rook: bool,
    version: String,
    url: String,
    sum: String,
    size: u64,
}

static BUSY: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
static FOUND: Mutex<Option<New>> = Mutex::new(None);
static NOTE: Mutex<String> = Mutex::new(String::new());

fn dir() -> PathBuf {
    data().join("update")
}
fn part(new: &New) -> PathBuf {
    dir().join(new.sum.get(..16).unwrap_or("download")).with_extension("part")
}
fn checked() -> PathBuf {
    data().join("update-checked.txt")
}
fn version_file() -> PathBuf {
    dir().join("version.txt")
}

/// Where a newer Rook waits until the browser is closed.
pub fn setup() -> PathBuf {
    dir().join("RookSetup.exe")
}

/// What is ready to be put in place: a whole new Rook or only its engine, and which version.
fn waiting() -> Option<(bool, String)> {
    if setup().exists() {
        return Some((true, fs::read_to_string(version_file()).unwrap_or_default()));
    }
    engine::update_waiting().then(|| (false, engine::info_in(&engine::new_dir()).version))
}

pub fn is_ready() -> bool {
    waiting().is_some()
}

/// Removes what an update left behind, except for a download that isn't finished.
pub fn tidy() {
    for e in fs::read_dir(dir()).into_iter().flatten().flatten() {
        if e.path().extension().is_none_or(|x| x != "part") {
            let _ = fs::remove_file(e.path());
        }
    }
}

pub fn state() -> Value {
    let (busy, found, ready) = (BUSY.load(SeqCst), FOUND.lock().unwrap().clone(), waiting());
    let step = match (busy, &found, &ready) {
        (true, Some(_), _) => "getting",
        (true, None, _) => "looking",
        (_, _, Some(_)) => "ready",
        (_, Some(_), _) => "found",
        _ => "none",
    };
    let (rook, version) = ready.filter(|_| step == "ready").or_else(|| found.as_ref().map(|n| (n.rook, n.version.clone()))).unwrap_or_default();
    let got = found.as_ref().and_then(|n| fs::metadata(part(n)).ok()).map_or(0, |m| m.len());
    json!({ "step": step, "rook": rook, "version": version, "size": found.map_or(0, |n| n.size), "got": got, "note": *NOTE.lock().unwrap() })
}

fn address(url: &str) -> String {
    #[cfg(feature = "testing")]
    if let Ok(from) = std::env::var("ROOK_UPDATES_FROM") {
        return format!("{from}/{}.json", if url == ROOK { "rook" } else { "engine" });
    }
    url.into()
}

/// A release of Rook that is newer than this one. `RookUpdate-<version>-<engine>-<build>.exe` is the small one,
/// without an engine, for when `fits` says that yours can stay.
fn newer_rook(release: &Value, fits: impl Fn(&str, &str) -> bool) -> Option<New> {
    let tag = release["tag_name"].as_str()?.trim_start_matches('v');
    if engine::parts(tag) <= engine::parts(env!("CARGO_PKG_VERSION")) {
        return None;
    }
    let files = release["assets"].as_array()?;
    let named = |what: &dyn Fn(&str) -> bool| files.iter().find(|x| x["name"].as_str().and_then(|n| n.strip_suffix(".exe")).is_some_and(what));
    let small = named(&|n| {
        let mut words = n.split('-');
        words.next() == Some("RookUpdate") && words.next() == Some(tag) && fits(words.next().unwrap_or(""), words.next().unwrap_or(""))
    });
    let a = small.or_else(|| named(&|n| n.starts_with("RookSetup")))?;
    Some(New { rook: true, version: tag.into(), url: a["browser_download_url"].as_str()?.into(), sum: a["digest"].as_str()?.strip_prefix("sha256:")?.into(), size: a["size"].as_u64().unwrap_or(0) })
}

fn look() -> io::Result<Option<New>> {
    if let Some(n) = engine::latest(&address(ROOK)).ok().and_then(|r| newer_rook(&r, engine::fits)) {
        return Ok(Some(n));
    }
    let release = engine::latest(&address(ENGINE))?;
    let tag = release["tag_name"].as_str().filter(|t| !t.is_empty()).ok_or_else(|| fail("the update page didn't name a version"))?;
    if engine::parts(tag) <= engine::parts(&engine::info().version) {
        return Ok(None);
    }
    let (url, sum, size) = engine::windows_zip(&release)?;
    Ok(Some(New { rook: false, version: tag.into(), url, sum, size }))
}

fn get(new: &New) -> io::Result<()> {
    let to = part(new);
    fs::create_dir_all(dir())?;
    for e in fs::read_dir(dir())?.flatten().filter(|e| e.path() != to && e.path().extension().is_some_and(|x| x == "part")) {
        let _ = fs::remove_file(e.path());
    }
    engine::download(&new.url, &new.sum, &to, Some(&STOP))?;
    if new.rook {
        fs::write(version_file(), &new.version)?;
        return fs::rename(to, setup());
    }
    engine::install(&to)?;
    fs::remove_file(to)
}

fn work(download: bool) -> io::Result<String> {
    *FOUND.lock().unwrap() = None;
    let Some(new) = look()? else { return Ok("Rook is up to date.".into()) };
    if waiting() != Some((new.rook, new.version.clone())) {
        *FOUND.lock().unwrap() = Some(new.clone());
        if download {
            get(&new)?;
            *FOUND.lock().unwrap() = None;
        }
    }
    Ok(String::new())
}

fn start(download: bool, by_itself: bool) {
    if BUSY.swap(true, SeqCst) {
        return;
    }
    NOTE.lock().unwrap().clear();
    thread::spawn(move || {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST};
        // SAFETY: this only concerns the thread it is called from.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST) };
        match work(download) {
            Ok(note) => {
                // Found but not downloaded, it has to be found again after the next start.
                if FOUND.lock().unwrap().is_none() {
                    let _ = fs::write(checked(), engine::now().to_string());
                }
                if !by_itself {
                    *NOTE.lock().unwrap() = note;
                }
            }
            // Without a connection it is tried again later. Only someone who asked wants to hear about it.
            Err(e) if !by_itself => *NOTE.lock().unwrap() = format!("Update failed: {e}"),
            Err(_) => {}
        }
        BUSY.store(false, SeqCst);
    });
}

/// From the button. If you want to be told first, the first press looks and the second one downloads.
pub fn ask(store: &Store) {
    let told = FOUND.lock().unwrap().is_some();
    start(told || store.text("updates") != "ask", false);
}

/// For `rook.exe update`.
pub fn now() -> io::Result<String> {
    let note = work(true)?;
    Ok(match waiting() {
        Some((rook, version)) if note.is_empty() => format!("{} {version} is ready. Close all Rook windows and open Rook again.", if rook { "Rook" } else { "Engine" }),
        _ => note,
    })
}

fn is_time(last: &str, now: u64) -> bool {
    last.trim().parse::<u64>().map_or(true, |t| now < t || now - t >= EVERY)
}

/// Once a day while Rook is open, unless you turned it off. Between looks this only sleeps.
pub fn keep_looking() {
    let wait = |seconds: u64| {
        #[cfg(feature = "testing")]
        let seconds = std::env::var("ROOK_UPDATES_AFTER").ok().and_then(|s| s.parse().ok()).unwrap_or(seconds);
        thread::sleep(Duration::from_secs(seconds));
    };
    thread::spawn(move || {
        wait(60);
        loop {
            let mode = Store::new(&data()).text("updates");
            if mode != "off" && is_time(&fs::read_to_string(checked()).unwrap_or_default(), engine::now()) {
                start(mode == "auto", true);
            }
            wait(3600);
        }
    });
}

/// Rook is closing. A download goes on the next time.
pub fn stop() {
    STOP.store(true, SeqCst);
    for _ in 0..30 {
        if !BUSY.load(SeqCst) {
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_newer_versions_of_rook() {
        let release = |tag: &str| json!({ "tag_name": tag, "assets": [
            { "name": "Rook-99.0.1-portable.zip", "browser_download_url": "a", "digest": "sha256:1" },
            { "name": "RookUpdate-99.0.1-0.23.4.1-abc.exe", "browser_download_url": "s", "digest": "sha256:3", "size": 5 },
            { "name": "RookSetup-99.0.1.exe", "browser_download_url": "b", "digest": "sha256:2", "size": 9 } ] });
        let full = newer_rook(&release("v99.0.1"), |_, _| false).unwrap();
        assert_eq!((full.version.as_str(), full.url.as_str(), full.sum.as_str(), full.size), ("99.0.1", "b", "2", 9));
        let small = newer_rook(&release("v99.0.1"), |version, build| (version, build) == ("0.23.4.1", "abc")).unwrap();
        assert_eq!((small.url.as_str(), small.sum.as_str()), ("s", "3"));
        // The small one of another version is never taken.
        assert_eq!(newer_rook(&release("v99.0.2"), |_, _| true).unwrap().url, "b");
        for old in [concat!("v", env!("CARGO_PKG_VERSION")), "v0.9"] {
            assert!(newer_rook(&release(old), |_, _| true).is_none());
        }
        assert!(newer_rook(&json!({}), |_, _| true).is_none());
    }

    #[test]
    fn once_a_day() {
        assert!(is_time("", 1000) && is_time("nonsense", 1000));
        assert!(!is_time("1000", 1000 + EVERY - 1) && is_time("1000", 1000 + EVERY));
        // The clock was set back.
        assert!(is_time("5000", 1000));
    }
}
