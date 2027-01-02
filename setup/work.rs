//! Puts Rook in its folder and takes it out again.
use crate::{fail, shell};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::time::Duration;
use windows_sys::Win32::Storage::Compression::*;
use windows_sys::Win32::Storage::FileSystem::{GetCompressedFileSizeW, GetDiskFreeSpaceExW};
use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_Programs, FOLDERID_UserProgramFiles};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const ENTRY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Rook";
const MARK: &[u8] = b"ROOKPACK";
const NO_WINDOW: u32 = 0x0800_0000;
const UNINSTALL: &str = "uninstall.exe";
/// Everything that setup puts in the folder. Nothing else in there is ever removed.
const OURS: [&str; 11] = ["rook.exe", "rook.exe.old", "rook.exe.new", "engine", "engine.new", "engine.old", "stream", "stream.new", UNINSTALL, "LICENSE.txt", "NOTICES.txt"];

#[derive(Clone, Default)]
pub struct Plan {
    pub dir: PathBuf,
    pub desktop: bool,
    pub start: bool,
    pub list: bool,
    /// Only new files. Shortcuts and the rest stay the way you left them.
    pub update: bool,
}

#[derive(Default)]
pub struct Progress {
    /// Out of a thousand.
    pub done: AtomicU32,
    pub stop: AtomicBool,
}

pub fn here() -> io::Result<PathBuf> {
    std::env::current_exe()
}

/// The list of what follows this program in its own file.
fn contents() -> io::Result<(File, Value)> {
    let mut f = File::open(here()?)?;
    let (end, mut tail) = (f.seek(SeekFrom::End(0))?, [0u8; 16]);
    let broken = || fail("This download is incomplete. Download it again.");
    f.seek(SeekFrom::Start(end.checked_sub(16).ok_or_else(broken)?))?;
    f.read_exact(&mut tail)?;
    let at = u64::from_le_bytes(tail[..8].try_into().unwrap());
    if &tail[8..] != MARK || at >= end - 16 || end - at > 1 << 20 {
        return Err(broken());
    }
    let mut list = vec![0; (end - 16 - at) as usize];
    f.seek(SeekFrom::Start(at))?;
    f.read_exact(&mut list)?;
    Ok((f, serde_json::from_slice(&list).map_err(|_| broken())?))
}

pub fn installed_at() -> Option<PathBuf> {
    shell::get(ENTRY, "InstallLocation").map(PathBuf::from).filter(|p| p.join("rook.exe").exists())
}

pub fn usual_place() -> PathBuf {
    installed_at().or_else(|| shell::folder(&FOLDERID_UserProgramFiles).map(|p| p.join("Rook"))).unwrap_or_else(|| "C:\\Rook".into())
}

/// Desktop, Start menu, list of browsers. An update starts from what you have now.
pub fn usual_ticks() -> [bool; 3] {
    match installed_at() {
        Some(dir) => [desktop_link().is_some_and(|l| ours(&l, &dir)), start_link().is_some_and(|l| ours(&l, &dir)), shell::listed().is_some()],
        None => [true, true, false],
    }
}

/// A folder with other things in it gets a folder of its own inside.
pub fn place_in(chosen: &Path) -> PathBuf {
    let empty = fs::read_dir(chosen).map_or(true, |mut d| d.next().is_none());
    if chosen.join("rook.exe").exists() || (empty && chosen.parent().is_some()) { chosen.into() } else { chosen.join("Rook") }
}

fn numbers(v: &str) -> Vec<u32> {
    v.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

/// The version of the engine in this folder, and what stands for its exact contents.
fn engine_in(dir: &Path) -> (String, String) {
    let v: Value = fs::read(dir.join("engine").join("rook-engine.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let text = |name: &str| v[name].as_str().unwrap_or("").to_string();
    (text("version"), text("build"))
}

/// Windows refuses to open a running program for writing.
fn running(dir: &Path) -> bool {
    [dir.join("rook.exe"), dir.join("engine").join("chrome.exe"), dir.join("stream").join("chrome.exe")].iter().any(|f| f.exists() && fs::OpenOptions::new().write(true).open(f).is_err_and(|e| e.raw_os_error() == Some(32)))
}

fn wait_for_end(dir: &Path, seconds: u64) -> bool {
    for _ in 0..seconds * 5 {
        if !running(dir) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    !running(dir)
}

/// Tries for a moment, because virus scanners hold on to new files.
fn patiently<T>(mut job: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for _ in 0..25 {
        if let Ok(x) = job() {
            return Ok(x);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    job()
}

fn gone(p: &Path) -> io::Result<()> {
    match if p.is_dir() { fs::remove_dir_all(p) } else { fs::remove_file(p) } {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn unpack(file: &mut File, list: &Value, dir: &Path, skip_engine: bool, progress: &Progress) -> io::Result<()> {
    let broken = || fail("This download is damaged. Download it again.");
    let (blocks, mut files) = (list["blocks"].as_array().ok_or_else(broken)?, list["files"].as_array().ok_or_else(broken)?.iter());
    let total: u64 = blocks.iter().filter_map(|b| b[2].as_u64()).sum::<u64>().max(1);
    let (mut out, mut left, mut written): (Option<File>, u64, u64) = (None, 0, 0);
    for b in blocks {
        let (Some(at), Some(small), Some(size), Some(sum)) = (b[0].as_u64(), b[1].as_u64(), b[2].as_u64(), b[3].as_str()) else { return Err(broken()) };
        if small > 1 << 28 || size > 1 << 28 {
            return Err(broken());
        }
        let (mut packed, mut raw, mut got) = (vec![0u8; small as usize], vec![0u8; size as usize], 0usize);
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut packed)?;
        if Sha256::digest(&packed).iter().map(|b| format!("{b:02x}")).collect::<String>() != sum {
            return Err(broken());
        }
        let mut h = null_mut();
        // SAFETY: both buffers are passed with their sizes, and the handle is closed right after.
        let ok = unsafe {
            CreateDecompressor(COMPRESS_ALGORITHM_LZMS, null(), &mut h) != 0 && {
                let ok = Decompress(h, packed.as_ptr() as _, packed.len(), raw.as_mut_ptr() as _, raw.len(), &mut got);
                CloseDecompressor(h);
                ok != 0
            }
        };
        if !ok || got != raw.len() {
            return Err(broken());
        }
        let mut rest = &raw[..];
        while !rest.is_empty() {
            if progress.stop.load(SeqCst) {
                return Err(fail(""));
            }
            while left == 0 {
                let f = files.next().ok_or_else(broken)?;
                let (name, size) = (f[0].as_str().ok_or_else(broken)?, f[1].as_u64().ok_or_else(broken)?);
                let path = Path::new(name);
                if !path.components().all(|c| matches!(c, Component::Normal(_))) || name.contains(':') {
                    return Err(broken());
                }
                let engine = name.strip_prefix("engine/");
                out = if engine.is_some() && skip_engine {
                    None
                } else {
                    let to = match engine {
                        Some(inner) => dir.join("engine.new").join(inner),
                        None if name == "rook.exe" => dir.join("rook.exe.new"),
                        None => dir.join(path),
                    };
                    fs::create_dir_all(to.parent().unwrap_or(dir))?;
                    Some(File::create(to)?)
                };
                left = size;
            }
            let n = rest.len().min(left as usize).min(1 << 20);
            if let Some(f) = &mut out {
                f.write_all(&rest[..n])?;
            }
            rest = &rest[n..];
            left -= n as u64;
            written += n as u64;
            progress.done.store((written * 600 / total) as u32, SeqCst);
        }
    }
    // A file may be empty and come last.
    if left > 0 { Err(broken()) } else { Ok(()) }
}

/// Lets Windows keep the engine's files packed, which more than halves the space they take. A drive that can't do
/// that keeps them as they are.
fn shrink(dir: &Path, progress: &Progress) -> io::Result<()> {
    let windows = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from);
    let (mut c, nothing) = (Command::new(windows.join("System32").join("compact.exe")), || Stdio::null());
    c.args(["/c", "/exe:lzx", "/i", "/q"]).arg(format!("/s:{}", dir.display())).creation_flags(NO_WINDOW);
    let Ok(mut child) = c.stdin(nothing()).stdout(nothing()).stderr(nothing()).spawn() else { return Ok(()) };
    while child.try_wait()?.is_none() {
        if progress.stop.load(SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(fail(""));
        }
        // It doesn't say how far it is, so the bar slows down towards the end.
        let done = progress.done.load(SeqCst);
        progress.done.store(done + (960 - done.min(960)) / 30, SeqCst);
        std::thread::sleep(Duration::from_millis(150));
    }
    Ok(())
}

/// What the files of Rook really take on this drive.
fn space(dir: &Path) -> u64 {
    fs::read_dir(dir).into_iter().flatten().flatten().map(|e| {
        let (path, mut high) = (e.path(), 0);
        if path.is_dir() {
            return space(&path);
        }
        // SAFETY: the text is zero-terminated and the number outlives the call.
        let low = unsafe { GetCompressedFileSizeW(crate::wide(&path).as_ptr(), &mut high) };
        ((high as u64) << 32) + low as u64
    }).sum()
}

/// The new version takes the old one's place. If anything goes wrong the old one comes back.
fn swap(dir: &Path, name: &str) -> io::Result<()> {
    let (now, new, old) = (dir.join(name), dir.join(format!("{name}.new")), dir.join(format!("{name}.old")));
    if !new.exists() {
        return Ok(());
    }
    patiently(|| gone(&old))?;
    if now.exists() {
        patiently(|| fs::rename(&now, &old))?;
    }
    if let Err(e) = patiently(|| fs::rename(&new, &now)) {
        let _ = fs::rename(&old, &now);
        return Err(e);
    }
    Ok(())
}

pub fn install(plan: &Plan, progress: &Progress) -> io::Result<()> {
    let (mut file, list) = contents()?;
    let dir = &plan.dir;
    if !dir.is_absolute() || dir.parent().is_none() {
        return Err(fail("Choose a folder for Rook."));
    }
    let fresh = !dir.exists();
    if !wait_for_end(dir, if plan.update { 30 } else { 0 }) {
        return Err(fail("Rook is open. Close all its windows, then try again."));
    }
    let denied = |e: io::Error| if e.kind() == io::ErrorKind::PermissionDenied { fail("Windows doesn\u{2019}t let you put files in this folder. Choose another one.") } else { e };
    fs::create_dir_all(dir).map_err(denied)?;
    let ((version, build), newest) = (engine_in(dir), list["engine"].as_str().unwrap_or(""));
    // The small update comes without an engine. The full setup puts it in again, which also repairs a damaged one.
    let whole = list["files"].as_array().into_iter().flatten().any(|f| f[0].as_str().is_some_and(|n| n.starts_with("engine/")));
    let skip = numbers(&version) > numbers(newest) || (!whole && !build.is_empty() && list["build"] == *build);
    if !whole && !skip {
        return Err(fail("This file only updates a Rook that has the same engine. Use RookSetup instead."));
    }
    let (need, mut free) = (list["blocks"].as_array().into_iter().flatten().filter_map(|b| b[2].as_u64()).sum::<u64>() + (64 << 20), 0u64);
    // SAFETY: the text is zero-terminated and the number outlives the call.
    unsafe { GetDiskFreeSpaceExW(crate::wide(dir).as_ptr(), &mut free, null_mut(), null_mut()) };
    if free > 0 && free < need {
        return Err(fail(format!("This drive needs {} MB of free space.", need >> 20)));
    }
    let result = (|| {
        gone(&dir.join("engine.new"))?;
        unpack(&mut file, &list, dir, skip, progress).map_err(denied)?;
        if progress.stop.load(SeqCst) {
            return Err(fail(""));
        }
        let about = dir.join("engine.new").join("rook-engine.json");
        if let Some(mut v) = fs::read(&about).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
            v["installed"] = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()).into();
            fs::write(&about, v.to_string())?;
        }
        if dir.join("engine.new").exists() {
            shrink(&dir.join("engine.new"), progress)?;
        }
        swap(dir, "engine")?;
        swap(dir, "rook.exe")
    })();
    if let Err(e) = result {
        for n in ["engine.new", "rook.exe.new"] {
            let _ = gone(&dir.join(n));
        }
        if fresh {
            // Only a folder that was made just now, and only what was put in it.
            for n in OURS {
                let _ = gone(&dir.join(n));
            }
            let _ = fs::remove_dir(dir);
        }
        return Err(e);
    }
    for n in ["engine.old", "rook.exe.old"] {
        let _ = patiently(|| gone(&dir.join(n)));
    }
    progress.done.store(980, SeqCst);

    let exe = dir.join("rook.exe");
    let mine = installed_at().is_some_and(|p| same(&p, dir));
    if plan.update && !mine {
        // A portable copy leaves no traces in Windows.
        progress.done.store(1000, SeqCst);
        return Ok(());
    }
    let mut program = vec![0; list["program"].as_u64().unwrap_or(0) as usize];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut program)?;
    fs::write(dir.join(UNINSTALL), program)?;
    let size = space(&dir.join("engine")) + (2 << 20);
    let (remover, path) = (dir.join(UNINSTALL).display().to_string(), dir.display().to_string());
    for (name, value) in [
        ("DisplayName", "Rook"), ("DisplayVersion", VERSION), ("Publisher", "Rook contributors"), ("InstallLocation", &path),
        ("DisplayIcon", &format!("{},0", exe.display())), ("UninstallString", &format!("\"{remover}\"")),
        ("QuietUninstallString", &format!("\"{remover}\" --silent")), ("URLInfoAbout", env!("CARGO_PKG_REPOSITORY")),
    ] {
        shell::set(ENTRY, name, value)?;
    }
    for (name, value) in [("EstimatedSize", (size >> 10) as u32), ("NoModify", 1), ("NoRepair", 1)] {
        shell::set_number(ENTRY, name, value)?;
    }
    if !plan.update {
        for (wanted, file) in [(plan.desktop, desktop_link()), (plan.start, start_link())] {
            let Some(file) = file else { continue };
            if wanted {
                shell::shortcut(&file, &exe, "Private, lightweight web browser")?;
            } else if ours(&file, dir) {
                gone(&file)?;
            }
        }
        if plan.list {
            shell::list_as_browser(&exe)?;
        }
    }
    progress.done.store(1000, SeqCst);
    Ok(())
}

fn desktop_link() -> Option<PathBuf> {
    shell::folder(&FOLDERID_Desktop).map(|p| p.join("Rook.lnk"))
}
fn start_link() -> Option<PathBuf> {
    shell::folder(&FOLDERID_Programs).map(|p| p.join("Rook.lnk"))
}

fn same(a: &Path, b: &Path) -> bool {
    let plain = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    plain(a) == plain(b)
}

/// Whether a shortcut starts the Rook in this folder.
fn ours(link: &Path, dir: &Path) -> bool {
    link.exists() && shell::shortcut_target(link).is_some_and(|t| same(&t, &dir.join("rook.exe")))
}

/// Where this Rook keeps your data.
pub fn data(dir: &Path) -> Option<PathBuf> {
    let inside = dir.join("data");
    if inside.is_dir() { Some(inside) } else { shell::folder(&FOLDERID_LocalAppData).map(|p| p.join("Rook").join("data")).filter(|p| p.is_dir()) }
}

pub fn uninstall(dir: &Path, delete_data: bool) -> io::Result<()> {
    if !dir.join("rook.exe").exists() && !dir.join(UNINSTALL).exists() {
        return Err(fail("Rook isn\u{2019}t in this folder."));
    }
    // A Rook that was closed a moment ago is still putting its things away.
    if !wait_for_end(dir, 6) {
        return Err(fail("Rook is open. Close all its windows, then try again."));
    }
    let data = data(dir);
    for place in [shell::folder(&FOLDERID_Desktop), shell::folder(&FOLDERID_Programs)].into_iter().flatten() {
        for e in fs::read_dir(place).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if name.starts_with("rook") && name.ends_with(".lnk") && ours(&e.path(), dir) {
                gone(&e.path())?;
            }
        }
    }
    if shell::listed().is_some_and(|p| same(&p, &dir.join("rook.exe"))) {
        shell::unlist_as_browser();
    }
    for n in OURS {
        patiently(|| gone(&dir.join(n)))?;
    }
    if let Some(d) = data.filter(|_| delete_data) {
        patiently(|| gone(&d))?;
        if let Some(parent) = d.parent().filter(|p| !same(p, dir)) {
            let _ = fs::remove_dir(parent);
        }
    }
    // Only goes if it is empty.
    let _ = fs::remove_dir(dir);
    if shell::get(ENTRY, "InstallLocation").is_some_and(|p| same(Path::new(&p), dir)) {
        shell::remove(ENTRY);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_folders_get_one_inside() {
        let t = std::env::temp_dir().join(format!("rook-place-{}", std::process::id()));
        fs::create_dir_all(&t).unwrap();
        assert_eq!(place_in(&t), t);
        fs::write(t.join("other.txt"), "").unwrap();
        assert_eq!(place_in(&t), t.join("Rook"));
        fs::write(t.join("rook.exe"), "").unwrap();
        assert_eq!(place_in(&t), t);
        fs::remove_dir_all(t).unwrap();
        assert_eq!(place_in(Path::new("C:\\")), Path::new("C:\\Rook"));
    }

    #[test]
    fn a_failed_swap_changes_nothing() {
        let t = std::env::temp_dir().join(format!("rook-swap-{}", std::process::id()));
        fs::create_dir_all(&t).unwrap();
        fs::write(t.join("a"), "old").unwrap();
        swap(&t, "a").unwrap();
        assert_eq!(fs::read_to_string(t.join("a")).unwrap(), "old");
        fs::write(t.join("a.new"), "new").unwrap();
        swap(&t, "a").unwrap();
        assert_eq!(fs::read_to_string(t.join("a")).unwrap(), "new");
        fs::remove_dir_all(t).unwrap();
    }
}
