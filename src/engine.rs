//! Installs and updates the engine. Uses the curl, tar and signature check that come with Windows,
//! so Rook needs no network code of its own.
use crate::{brand, fail, lists::{self, Lists}, pak, profile, root};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, io};

const LATEST: &str = "https://api.github.com/repos/imputnet/helium-windows/releases/latest";
const OWN: &str = "https://api.github.com/repos/Mohaymen009/rook/releases/latest";
const SIGNER: &str = "imput LLC";
const NO_WINDOW: u32 = 0x0800_0000;
const LIST_FILE: &str = "rook-blocklist.txt";
const DANGER_FILE: &str = "rook-danger-files.txt";
const INFO_FILE: &str = "rook-engine.json";

pub fn dir() -> PathBuf {
    root().join("engine")
}
fn new_dir() -> PathBuf {
    root().join("engine.new")
}
fn old_dir() -> PathBuf {
    root().join("engine.old")
}

pub struct Info {
    pub version: String,
    installed: u64,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Info {
    pub fn age_days(&self) -> u64 {
        now().saturating_sub(self.installed) / 86400
    }
}

pub fn info() -> Info {
    let v: serde_json::Value = fs::read(dir().join(INFO_FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    Info { version: v["version"].as_str().unwrap_or("").into(), installed: v["installed"].as_u64().unwrap_or(0) }
}

pub fn blocklist() -> io::Result<Lists> {
    Ok(Lists::load(&fs::read_to_string(dir().join(LIST_FILE))?))
}

pub fn is_dangerous_file(url: &str) -> io::Result<bool> {
    Ok(lists::is_dangerous_file(&fs::read_to_string(dir().join(DANGER_FILE))?, url))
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
    c.creation_flags(NO_WINDOW);
    c
}

fn run(c: &mut Command, what: &str) -> io::Result<Vec<u8>> {
    let out = c.output()?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    Err(fail(format!("{what}: {}", String::from_utf8_lossy(&out.stderr).trim())))
}

fn parts(v: &str) -> Vec<u32> {
    v.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

fn latest(url: &str) -> io::Result<serde_json::Value> {
    let body = run(tool("curl.exe").args(["-sS", "--fail", "--proto", "=https", "--max-time", "30", url]), "couldn't check for updates")?;
    Ok(serde_json::from_slice(&body)?)
}

fn download(url: &str, want: &str, to: &Path) -> io::Result<()> {
    run(tool("curl.exe").args(["-sS", "--fail", "-L", "--proto", "=https", "--max-time", "1800", "-o"]).arg(to).arg(url), "download failed")?;
    if sha256(to)? != want.to_ascii_lowercase() {
        let _ = fs::remove_file(to);
        return Err(fail("the download doesn't match its checksum"));
    }
    Ok(())
}

fn update_dir() -> PathBuf {
    crate::data().join("update")
}

/// Where a newer Rook waits until the browser is closed.
pub fn new_setup() -> PathBuf {
    update_dir().join("RookSetup.exe")
}

/// Removes what an update left behind.
pub fn tidy() {
    let _ = fs::remove_dir_all(update_dir());
}

/// The address and checksum of the setup program in a release that is newer than this Rook.
fn newer_rook(release: &serde_json::Value) -> Option<(String, String, String)> {
    let tag = release["tag_name"].as_str()?.trim_start_matches('v');
    if parts(tag) <= parts(env!("CARGO_PKG_VERSION")) {
        return None;
    }
    let a = release["assets"].as_array()?.iter().find(|x| x["name"].as_str().is_some_and(|n| n.starts_with("RookSetup") && n.ends_with(".exe")))?;
    Some((tag.into(), a["browser_download_url"].as_str()?.into(), a["digest"].as_str()?.strip_prefix("sha256:")?.into()))
}

/// Looks for a newer Rook first. Security fixes of the engine often come sooner, so without one
/// it looks for a newer engine too.
pub fn update() -> io::Result<String> {
    if let Some((version, url, sum)) = latest(OWN).ok().as_ref().and_then(newer_rook) {
        fs::create_dir_all(update_dir())?;
        let part = update_dir().join("RookSetup.part");
        download(&url, &sum, &part)?;
        fs::rename(part, new_setup())?;
        return Ok(format!("Rook {version} is ready. Close all Rook windows and open Rook again."));
    }
    let release = latest(LATEST)?;
    let tag = release["tag_name"].as_str().unwrap_or("");
    if tag.is_empty() {
        return Err(fail("the update page didn't name a version"));
    }
    if parts(tag) <= parts(&info().version) {
        return Ok("Up to date.".into());
    }
    let asset = release["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"].as_str().is_some_and(|n| n.ends_with("_x64-windows.zip"))))
        .ok_or_else(|| fail("no Windows download in the new version"))?;
    let (Some(url), Some(want)) = (asset["browser_download_url"].as_str(), asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:"))) else {
        return Err(fail("the new version has no checksum"));
    };
    let work = crate::data().join("update");
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work)?;
    let zip = work.join("engine.zip");
    let result = (|| {
        download(url, want, &zip)?;
        install(&zip)?;
        Ok(format!("Version {tag} is ready. Close all Rook windows and open Rook again."))
    })();
    let _ = fs::remove_dir_all(&work);
    result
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

/// Takes a Helium folder or zip and leaves a checked, prepared engine in `engine.new`.
pub fn install(source: &Path) -> io::Result<()> {
    let to = new_dir();
    let _ = fs::remove_dir_all(&to);
    if source.is_dir() {
        copy_dir(source, &to)?;
    } else {
        let temp = root().join("engine.unpack");
        let _ = fs::remove_dir_all(&temp);
        fs::create_dir_all(&temp)?;
        if let Err(e) = run(tool("tar.exe").arg("-xf").arg(source).arg("-C").arg(&temp), "couldn't unpack") {
            let _ = fs::remove_dir_all(&temp);
            return Err(e);
        }
        let inner = fs::read_dir(&temp)?.flatten().map(|e| e.path()).find(|p| p.join("chrome.exe").exists());
        fs::rename(inner.unwrap_or_else(|| temp.clone()), &to)?;
        let _ = fs::remove_dir_all(&temp);
    }
    for f in ["chrome.exe", "chrome.dll", "chrome_elf.dll"] {
        check_signature(&to.join(f))?;
    }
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
    fs::write(to.join(DANGER_FILE), files.join("\n"))?;
    fs::write(to.join(LIST_FILE), list.save())?;

    own_pages(&mut resources)?;
    brand::pages(&mut resources)?;
    fs::write(&pack, resources.to_bytes())?;
    for e in fs::read_dir(to.join("locales"))? {
        let file = e?.path();
        if file.extension().is_some_and(|x| x == "pak") {
            rename_strings(&file)?;
        }
    }
    let report = brand::engine(&to)?;
    if !report.missing.is_empty() {
        eprintln!("Some of Rook's changes don't fit this engine: {}.", report.missing.join(", "));
    }
    let about = serde_json::json!({ "version": version, "installed": now(), "passwords": report.passwords });
    profile::write(&to.join(INFO_FILE), about.to_string().as_bytes())
}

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

/// Texts of the browser's own pages and menus. The authors of the engine keep their credit.
fn renamed(text: &str) -> Option<String> {
    if text == "The Helium Authors" {
        return Some("Rook contributors".into());
    }
    let mut out = brand::words(text).replace("helium://", "chrome://");
    if let Some(rest) = out.strip_prefix("Version $1 (") {
        out = format!("Version {}, engine $1 ({rest}", env!("CARGO_PKG_VERSION"));
    }
    (out != text).then_some(out)
}

fn rename_strings(file: &Path) -> io::Result<()> {
    let mut p = pak::Pak::parse(&fs::read(file)?)?;
    for data in p.items.values_mut() {
        let Ok(text) = String::from_utf8(pak::unpack(data)?) else { continue };
        if let Some(new) = renamed(&text) {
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
        assert!(renamed("Copyright The Helium Authors").is_none());
        assert!(renamed("Version $1 ($4)").unwrap().ends_with(", engine $1 ($4)"));
        assert!(renamed(&renamed("Version $1 ($4)").unwrap()).is_none());
    }

    #[test]
    fn only_newer_versions_of_rook() {
        let release = |tag: &str| serde_json::json!({ "tag_name": tag, "assets": [
            { "name": "Rook-portable.zip", "browser_download_url": "a", "digest": "sha256:1" },
            { "name": "RookSetup-9.exe", "browser_download_url": "b", "digest": "sha256:2" } ] });
        assert_eq!(newer_rook(&release("v99.0.1")).unwrap(), ("99.0.1".into(), "b".into(), "2".into()));
        assert!(newer_rook(&release(concat!("v", env!("CARGO_PKG_VERSION")))).is_none());
        assert!(newer_rook(&release("v0.9")).is_none());
        assert!(newer_rook(&serde_json::json!({})).is_none());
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
