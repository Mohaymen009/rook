//! Installs the engine. Uses the curl, tar and signature check that come with Windows,
//! so Rook needs no network code of its own.
use crate::{brand, fail, lists::{self, Lists}, pak, profile, root};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{fs, io};

const HTTPS: &str = if cfg!(feature = "testing") { "=https,http" } else { "=https" };
const BY_VERSION: &str = "https://api.github.com/repos/imputnet/helium-windows/releases/tags/";
const SIGNER: &str = "imput LLC";
/// Without a window, and only when nothing else wants the processor.
const QUIETLY: u32 = 0x0800_0000 | 0x4000;
const LIST_FILE: &str = "rook-blocklist.txt";
const DANGER_FILE: &str = "rook-danger-files.bin";
const INFO_FILE: &str = "rook-engine.json";
pub use brand::UNUSED;

pub fn dir() -> PathBuf {
    root().join("engine")
}
pub fn new_dir() -> PathBuf {
    root().join("engine.new")
}
fn old_dir() -> PathBuf {
    root().join("engine.old")
}

pub struct Info {
    pub version: String,
    /// Stands for the exact contents. Two engines with the same one are the same.
    build: String,
    installed: u64,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Info {
    pub fn age_days(&self) -> u64 {
        now().saturating_sub(self.installed) / 86400
    }
}

pub fn info() -> Info {
    info_in(&dir())
}

pub fn info_in(dir: &Path) -> Info {
    let v: serde_json::Value = fs::read(dir.join(INFO_FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    Info { version: v["version"].as_str().unwrap_or("").into(), build: v["build"].as_str().unwrap_or("").into(), installed: v["installed"].as_u64().unwrap_or(0) }
}

pub fn blocklist() -> io::Result<Lists> {
    Ok(Lists::load(&fs::read_to_string(dir().join(LIST_FILE))?))
}

pub fn is_dangerous_file(url: &str) -> io::Result<bool> {
    let list = match fs::read(dir().join(DANGER_FILE)) {
        // An engine that Rook 1.0 prepared has the same list as text.
        Err(_) => lists::pack_files(fs::read_to_string(dir().join("rook-danger-files.txt"))?.lines()),
        Ok(list) => list,
    };
    Ok(lists::is_dangerous_file(&list, url))
}

/// The info file is written last, so its presence means the folder is complete.
pub fn update_waiting() -> bool {
    new_dir().join(INFO_FILE).exists()
}

/// Swaps in a finished update. Windows refuses the rename while any window still uses the engine;
/// then it waits for the next start.
pub fn apply_waiting() -> io::Result<()> {
    if update_waiting() {
        let _ = fs::remove_dir_all(old_dir());
        if !dir().exists() || fs::rename(dir(), old_dir()).is_ok() {
            if let Err(e) = fs::rename(new_dir(), dir()) {
                let _ = fs::rename(old_dir(), dir());
                return Err(e);
            }
        }
    }
    let _ = fs::remove_dir_all(old_dir());
    Ok(())
}

fn tool(name: &str) -> Command {
    let windows = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from);
    let mut c = Command::new(windows.join("System32").join(name));
    c.creation_flags(QUIETLY);
    c
}

fn run(c: &mut Command, what: &str) -> io::Result<Vec<u8>> {
    let out = c.output()?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    Err(fail(format!("{what}: {}", String::from_utf8_lossy(&out.stderr).trim())))
}

pub fn parts(v: &str) -> Vec<u32> {
    v.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

pub fn latest(url: &str) -> io::Result<serde_json::Value> {
    let body = run(tool("curl.exe").args(["-sS", "--fail", "--proto", HTTPS, "--max-time", "30", url]), "couldn't check for updates")?;
    Ok(serde_json::from_slice(&body)?)
}

/// Address, checksum and size of the untouched engine in a release.
pub fn windows_zip(release: &serde_json::Value) -> io::Result<(String, String, u64)> {
    let asset = release["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"].as_str().is_some_and(|n| n.ends_with("_x64-windows.zip"))))
        .ok_or_else(|| fail("no Windows download in the new version"))?;
    match (asset["browser_download_url"].as_str(), asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:"))) {
        (Some(url), Some(sum)) => Ok((url.into(), sum.into(), asset["size"].as_u64().unwrap_or(0))),
        _ => Err(fail("the new version has no checksum")),
    }
}

/// The same for the version that is installed now.
pub fn original(version: &str) -> io::Result<(String, String, u64)> {
    windows_zip(&latest(&format!("{BY_VERSION}{version}")).map_err(|e| fail(e.to_string().replace("check for updates", "reach GitHub")))?)
}

/// Goes on where an interrupted download stopped. `stop` ends it early and keeps what is there.
pub fn download(url: &str, want: &str, to: &Path, stop: Option<&AtomicBool>) -> io::Result<()> {
    let right = || Ok::<_, io::Error>(to.exists() && sha256(to)? == want.to_ascii_lowercase());
    if right()? {
        return Ok(());
    }
    let mut c = tool("curl.exe");
    c.args(["-sS", "--fail", "-L", "--proto", HTTPS, "--connect-timeout", "30", "--speed-limit", "500", "--speed-time", "60", "-C", "-", "-o"]).arg(to).arg(url);
    let mut child = c.stdout(Stdio::null()).stderr(Stdio::piped()).spawn()?;
    while child.try_wait()?.is_none() {
        if stop.is_some_and(|s| s.load(SeqCst)) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(fail("stopped"));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let out = child.wait_with_output()?;
    if out.status.success() && right()? {
        return Ok(());
    }
    // The server's answer was an error (22) or the contents are wrong. A lost connection is worth going on from.
    if out.status.success() || matches!(out.status.code(), Some(22 | 33 | 36)) {
        let _ = fs::remove_file(to);
    }
    Err(fail(if out.status.success() { "the download doesn't match its checksum".into() } else { format!("download failed: {}", String::from_utf8_lossy(&out.stderr).trim()) }))
}

fn sha256(file: &Path) -> io::Result<String> {
    let mut h = Sha256::new();
    io::copy(&mut fs::File::open(file)?, &mut h)?;
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn copy_dir(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        let target = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &target)?;
        } else {
            fs::copy(e.path(), target)?;
        }
    }
    Ok(())
}

/// Takes a Helium folder or zip and leaves an untouched engine in `to`, after checking who signed it.
pub fn unpack(source: &Path, to: &Path) -> io::Result<()> {
    let _ = fs::remove_dir_all(to);
    if source.is_dir() {
        copy_dir(source, to)?;
    } else {
        let temp = to.with_extension("unpack");
        let _ = fs::remove_dir_all(&temp);
        fs::create_dir_all(&temp)?;
        if let Err(e) = run(tool("tar.exe").arg("-xf").arg(source).arg("-C").arg(&temp), "couldn't unpack") {
            let _ = fs::remove_dir_all(&temp);
            return Err(e);
        }
        let inner = fs::read_dir(&temp)?.flatten().map(|e| e.path()).find(|p| p.join("chrome.exe").exists());
        fs::rename(inner.unwrap_or_else(|| temp.clone()), to)?;
        let _ = fs::remove_dir_all(&temp);
    }
    for f in ["chrome.exe", "chrome.dll", "chrome_elf.dll"] {
        check_signature(&to.join(f))?;
    }
    Ok(())
}

/// Makes Rook's engine out of an untouched one and leaves it in `engine.new`.
pub fn install(source: &Path) -> io::Result<()> {
    let to = new_dir();
    unpack(source, &to)?;
    let version = fs::read_dir(&to)?
        .flatten()
        .find_map(|e| e.file_name().to_str()?.strip_suffix(".manifest").map(String::from))
        .ok_or_else(|| fail("the engine has no version"))?;

    let pack = to.join("resources.pak");
    let mut resources = pak::Pak::parse(&fs::read(&pack)?)?;
    let (mut texts, mut danger, mut files) = (Vec::new(), BTreeSet::new(), Vec::new());
    for d in resources.items.values().filter_map(|d| pak::unpack(d).ok()) {
        if lists::about_danger(&d) {
            let (hosts, paths) = lists::read_danger(&String::from_utf8_lossy(&d));
            danger.extend(hosts);
            files.extend(paths);
        } else if lists::wanted(&d) {
            texts.push(String::from_utf8_lossy(&d).into_owned());
        }
    }
    let mut list = Lists::build(texts.iter().map(String::as_str));
    list.danger = danger;
    if list.block.len() < 20_000 || list.danger.len() < 1_000 || files.len() < 10_000 {
        return Err(fail("the engine's filter lists are missing"));
    }
    fs::write(to.join(DANGER_FILE), lists::pack_files(files.iter().map(String::as_str)))?;
    fs::write(to.join(LIST_FILE), list.save())?;

    own_pages(&mut resources)?;
    brand::pages(&mut resources)?;
    fs::write(&pack, resources.to_bytes())?;
    rename_all(&to, false)?;
    let report = brand::engine(&to)?;
    if !report.missing.is_empty() {
        eprintln!("Some of Rook's changes don't fit this engine: {}.", report.missing.join(", "));
    }
    shrink(&to);
    let about = serde_json::json!({ "version": version, "build": build_of(&to)?, "installed": now(), "passwords": report.passwords });
    write_info(&to, about)
}

/// The same engine changed by the same Rook always gives the same answer, so an update can leave it where it is.
fn build_of(dir: &Path) -> io::Result<String> {
    fn walk(dir: &Path, name: &str, all: &mut Vec<String>) -> io::Result<()> {
        for e in fs::read_dir(dir)?.flatten() {
            let name = format!("{name}/{}", e.file_name().to_string_lossy());
            if e.file_type()?.is_dir() {
                walk(&e.path(), &name, all)?;
            } else {
                all.push(format!("{name} {}\n", sha256(&e.path())?));
            }
        }
        Ok(())
    }
    let mut all = Vec::new();
    walk(dir, "", &mut all)?;
    all.sort();
    Ok(Sha256::digest(all.concat()).iter().take(5).map(|b| format!("{b:02x}")).collect())
}

/// Whether an update made for this engine can leave yours alone, because it is the same or newer.
pub fn fits(version: &str, build: &str) -> bool {
    let mine = info();
    !mine.version.is_empty() && ((!build.is_empty() && mine.build == build) || parts(&mine.version) > parts(version))
}

/// Written last, because it stands for a complete folder.
pub fn write_info(to: &Path, about: serde_json::Value) -> io::Result<()> {
    profile::write(&to.join(INFO_FILE), about.to_string().as_bytes())
}

/// Lets Windows keep the files packed, which more than halves the space they take. Programs notice nothing, and it
/// only saves space, so failing is fine.
pub fn shrink(to: &Path) {
    let _ = tool("compact.exe").args(["/c", "/exe:lzx", "/i", "/q"]).arg(format!("/s:{}", to.display())).output();
}

/// Rook's engine can't play protected video. Its question about that says where it does play.
const VIDEO: [(&str, &str); 4] = [
    ("Install Widevine to play protected content", "This page has protected video"),
    ("Widevine is closed-source DRM software from Google.", "Rook plays protected video in its streaming window. Press the Rook button in the toolbar, then \u{201c}Open in streaming window\u{201d}. Nothing is installed here."),
    ("Widevine can't be installed while component updates", "Press the Rook button in the toolbar, then \u{201c}Open in streaming window\u{201d}."),
    ("Some streaming sites need Widevine to play protected video", "Rook plays protected video in its streaming window. Press the Rook button in the toolbar to open a page there."),
];

const NEW_TAB: &str = include_str!("../newtab/newtab.html");
/// Filters that make the ad blocker harder to notice. Helium's own short list is never updated from
/// outside, so they stay there.
const UNSEEN: &str = include_str!("unseen.txt");
const PRIVATE_LOOK: &str = include_str!("../newtab/private.css");
const NEW_TAB_CODE: &str = include_str!("../newtab/newtab.js");
/// Marks a page that Rook put in place, so installing from an engine Rook has changed works too.
const OURS: &str = "Rook's new tab page";

/// Puts Rook's new tab page in place of Helium's, and lets the ad blocker fetch new lists from its own
/// makers. Helium turns that off and fetches them through its online services, which you may not use.
fn own_pages(p: &mut pak::Pak) -> io::Result<()> {
    let (mut page, mut code, mut lists, mut fixes) = (0, 0, 0, 0);
    for data in p.items.values_mut() {
        let Ok(text) = String::from_utf8(pak::unpack(data)?) else { continue };
        let new = if text.contains("<ntp-app>") || (text.starts_with("<!doctype html>") && text.contains("id=\"tilesOn\"")) {
            page += 1;
            NEW_TAB.to_string()
        } else if text.contains("return\"ntp-app\"") || text.get(..120).is_some_and(|t| t.contains(OURS)) {
            code += 1;
            NEW_TAB_CODE.to_string()
        } else if text.contains("\"assets/assets.json\"") && text.contains("dnURLs\"") {
            lists += 1;
            text.replace("\"^cdnURLs\"", "\"cdnURLs\"").replace("\"^patchURLs\"", "\"patchURLs\"")
        } else if text.contains("id=\"incognitothemecss\"") {
            let plain = text.split("<style id=\"rook\">").next().unwrap_or("").trim_end_matches("</body>\n</html>\n");
            format!("{plain}<style id=\"rook\">\n{PRIVATE_LOOK}</style>\n</body>\n</html>\n")
        } else if text.starts_with("! Title: Helium - Unbreak") || text.starts_with("! Title: Rook - Unbreak") {
            fixes += 1;
            text.split("\n! Rook:").next().unwrap_or("").trim_end().to_string() + "\n" + UNSEEN
        } else {
            continue;
        };
        *data = pak::repack(new.as_bytes(), data)?;
    }
    // A security update must not fail because of this. Helium's own page is used then.
    if (page, code, lists, fixes) != (1, 1, 1, 1) {
        eprintln!("Some of Rook's changes don't fit this engine: new tab page {page} and {code}, list updates {lists}, extra filters {fixes}. Each should be 1.");
    }
    Ok(())
}

/// The name inside a certificate: `CN="Some Company, Inc.", O=...` gives `Some Company, Inc.`
fn common_name(subject: &str) -> String {
    let name = subject.split_once("CN=").map_or(subject, |(_, n)| n);
    match name.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next(),
        None => name.split(',').next(),
    }
    .unwrap_or("")
    .trim()
    .to_string()
}

/// Virus scanners register here so that other programs can use them. Microsoft's own does too.
pub fn has_scanner() -> bool {
    let key = "HKLM\\SOFTWARE\\Microsoft\\AMSI\\Providers";
    tool("reg.exe").args(["query", key]).output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("Providers\\{"))
}

/// Who signed a program, or nothing if Windows doesn't accept the signature.
pub fn signer(file: &Path) -> io::Result<Option<String>> {
    Ok(signature(file)?.strip_prefix("Valid|").map(common_name))
}

fn signature(file: &Path) -> io::Result<String> {
    let script = "$s = Get-AuthenticodeSignature -LiteralPath $env:ROOK_FILE; \"$($s.Status)|$($s.SignerCertificate.Subject)\"";
    let out = run(
        tool("WindowsPowerShell\\v1.0\\powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", script]).env("ROOK_FILE", file).env_remove("PSModulePath"),
        "couldn't check the signature",
    )?;
    Ok(String::from_utf8_lossy(&out).trim().to_string())
}

fn check_signature(file: &Path) -> io::Result<()> {
    let out = signature(file)?;
    if out.starts_with("Valid|") && out.contains(SIGNER) {
        return Ok(());
    }
    Err(fail(format!("{} isn't signed by the engine's makers ({})", file.display(), out.trim())))
}

/// `stream` is for the streaming window, which keeps the question about the video component as it is.
pub fn rename_all(to: &Path, stream: bool) -> io::Result<()> {
    for e in fs::read_dir(to.join("locales"))? {
        let file = e?.path();
        if file.extension().is_some_and(|x| x == "pak") {
            rename_strings(&file, stream)?;
        }
    }
    Ok(())
}

/// Texts of the browser's own pages and menus. The authors of the engine keep their credit.
fn renamed(text: &str) -> Option<String> {
    if text == "The Helium Authors" {
        return Some("Rook contributors".into());
    }
    let mut out = brand::words(text).replace("helium://", "chrome://");
    if let Some(rest) = out.strip_prefix("Version $1 (") {
        // Rook's own version is on its settings page. Here it would make every version's engine a different one.
        out = format!("Engine $1 ({rest}");
    }
    (out != text).then_some(out)
}

fn rename_strings(file: &Path, stream: bool) -> io::Result<()> {
    let mut p = pak::Pak::parse(&fs::read(file)?)?;
    for data in p.items.values_mut() {
        let Ok(text) = String::from_utf8(pak::unpack(data)?) else { continue };
        let video = VIDEO.iter().find(|(start, _)| !stream && text.starts_with(start)).map(|(_, new)| new.to_string());
        if let Some(new) = video.or_else(|| renamed(&text)) {
            *data = pak::repack(new.as_bytes(), data)?;
        }
    }
    fs::write(file, p.to_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(renamed("About &Helium").unwrap(), "About &Rook");
        assert_eq!(renamed("Helium services").unwrap(), "Rook services");
        assert_eq!(renamed("Dangerous$1Helium can check").unwrap(), "Dangerous$1Rook can check");
        assert!(renamed("Copyright The Helium Authors").is_none());
        assert_eq!(renamed("Version $1 ($4)").unwrap(), "Engine $1 ($4)");
        assert!(renamed(&renamed("Version $1 ($4)").unwrap()).is_none());
    }

    #[test]
    fn signer_names() {
        assert_eq!(common_name("CN=imput LLC, O=imput LLC, C=US"), "imput LLC");
        assert_eq!(common_name("CN=\"Valve, Corp.\", O=Valve"), "Valve, Corp.");
    }

    #[test]
    fn versions() {
        assert!(parts("0.23.10.1") > parts("0.23.4.1"));
        assert!(parts("0.23.4.1") <= parts("0.23.4.1"));
    }
}
