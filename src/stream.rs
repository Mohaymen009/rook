//! The streaming window: a second copy of the engine whose two main files are exactly as its makers signed them.
//! Netflix, Disney+ and others only play in such an engine. Rook's own engine has its name and password manager
//! changed, so it can't pass their check, and Rook doesn't try to get around it.
//! The copy is downloaded the first time you want it, and shares every other file with Rook's engine.
use crate::{data, engine, fail, root};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::Mutex;
use std::{fs, io};

const SIGNED: [&str; 4] = ["chrome.exe", "chrome.exe.sig", "chrome.dll", "chrome.dll.sig"];

static BUSY: AtomicBool = AtomicBool::new(false);
static SIZE: AtomicU64 = AtomicU64::new(0);
static NOTE: Mutex<String> = Mutex::new(String::new());

pub fn dir() -> PathBuf {
    root().join("stream")
}
fn new_dir() -> PathBuf {
    root().join("stream.new")
}
fn work() -> PathBuf {
    data().join("stream-download")
}

pub fn ready() -> bool {
    !engine::info_in(&dir()).version.is_empty()
}

/// The engine was updated after this copy was made.
pub fn is_old() -> bool {
    ready() && engine::info_in(&dir()).version != engine::info().version
}

pub fn busy() -> bool {
    BUSY.load(SeqCst)
}

pub fn state() -> Value {
    let got = fs::metadata(work().join("engine.zip")).map_or(0, |m| m.len());
    json!({ "ready": ready(), "busy": busy(), "got": got, "size": SIZE.load(SeqCst), "note": *NOTE.lock().unwrap() })
}

/// Only whole addresses of encrypted sites. This text ends up in the engine's command line.
pub fn is_address(url: &str) -> bool {
    url.strip_prefix("https://").is_some_and(|r| r.starts_with(|c: char| c.is_ascii_alphanumeric())) && url.len() < 8000 && !url.contains(|c: char| c.is_whitespace() || c.is_control() || c == '"')
}

pub fn start_get() {
    if BUSY.swap(true, SeqCst) {
        return;
    }
    NOTE.lock().unwrap().clear();
    std::thread::spawn(|| {
        if let Err(e) = get() {
            *NOTE.lock().unwrap() = e.to_string();
        }
        BUSY.store(false, SeqCst);
    });
}

/// Downloads the version that Rook's engine was made from.
pub fn get() -> io::Result<()> {
    let version = engine::info().version;
    let (url, sum, size) = engine::original(&version)?;
    SIZE.store(size, SeqCst);
    let _ = fs::remove_dir_all(work());
    fs::create_dir_all(work())?;
    let zip = work().join("engine.zip");
    let result = engine::download(&url, &sum, &zip, None).and_then(|_| build(&zip, &version)).and_then(|_| apply_waiting());
    let _ = fs::remove_dir_all(work());
    result
}

fn build(source: &Path, version: &str) -> io::Result<()> {
    let to = new_dir();
    engine::unpack(source, &to)?;
    if !SIGNED.iter().all(|n| to.join(n).exists()) {
        let _ = fs::remove_dir_all(&to);
        return Err(fail("This version of the engine can't play protected video."));
    }
    for name in engine::UNUSED {
        let _ = fs::remove_file(to.join(name));
    }
    share(&to, &engine::dir())?;
    engine::rename_all(&to, true)?;
    engine::shrink(&to);
    engine::write_info(&to, json!({ "version": version, "installed": engine::now() }))
}

/// Takes every file that both copies have from Rook's engine, as a second name for the same file, so it takes no space.
fn share(to: &Path, from: &Path) -> io::Result<()> {
    for e in fs::read_dir(to)? {
        let e = e?;
        let (here, there, name) = (e.path(), from.join(e.file_name()), e.file_name());
        if e.file_type()?.is_dir() {
            // The texts differ: here they ask about the video component.
            if name != "locales" {
                share(&here, &there)?;
            }
        } else if !SIGNED.iter().any(|n| name == *n) && there.is_file() {
            let spare = here.with_extension("rook-tmp");
            if fs::hard_link(&there, &spare).is_ok() || fs::copy(&there, &spare).is_ok() {
                fs::rename(&spare, &here)?;
            }
        }
    }
    Ok(())
}

/// Puts a finished copy in place. While the window is open Windows refuses, and it waits for the next time.
pub fn apply_waiting() -> io::Result<()> {
    if !engine::info_in(&new_dir()).version.is_empty() && (!dir().exists() || fs::remove_file(dir().join("chrome.exe")).is_ok()) {
        let _ = fs::remove_dir_all(dir());
        fs::rename(new_dir(), dir())?;
    }
    Ok(())
}

/// Takes the files away again. Your sign-ins in that window stay.
pub fn remove() -> io::Result<()> {
    if !dir().exists() {
        return Ok(());
    }
    fs::remove_file(dir().join("chrome.exe")).map_err(|_| fail("Close the streaming window first."))?;
    fs::remove_dir_all(dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_addresses_reach_the_engine() {
        assert!(is_address("https://www.netflix.com/browse?x=1"));
        for bad in ["http://a.test", "https://", "https://-a", "file:///c:/x", "https://a.test/ --no-sandbox", "https://a.test/\" --x", "--app=https://a.test", "javascript:1"] {
            assert!(!is_address(bad), "{bad}");
        }
    }

    #[test]
    fn signed_files_are_never_shared() {
        let t = std::env::temp_dir().join(format!("rook-stream-{}", std::process::id()));
        let (new, old) = (t.join("new"), t.join("old"));
        for (d, text) in [(&new, "signed"), (&old, "changed")] {
            fs::create_dir_all(d.join("locales")).unwrap();
            for n in ["chrome.dll", "resources.pak", "locales/en-US.pak"] {
                fs::write(d.join(n), text).unwrap();
            }
        }
        share(&new, &old).unwrap();
        let read = |n: &str| fs::read_to_string(new.join(n)).unwrap();
        assert_eq!((read("chrome.dll").as_str(), read("resources.pak").as_str(), read("locales/en-US.pak").as_str()), ("signed", "changed", "signed"));
        // An update of Rook's engine replaces its folder, and this copy keeps working.
        fs::remove_dir_all(&old).unwrap();
        assert_eq!(read("resources.pak"), "changed");
        fs::remove_dir_all(t).unwrap();
    }
}
