//! Shortcuts, and Rook's place in Windows' list of browsers. Used by Rook and by its setup program.
//! Everything is for your own Windows account only, so nothing here needs an administrator.
use crate::{fail, wide};
use std::ffi::c_void;
use std::io;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::core::{GUID, HRESULT, PCWSTR};
use windows_sys::Win32::Foundation::{CloseHandle, LocalFree};
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::Cryptography::{BCryptHash, BCRYPT_MD5_ALG_HANDLE};
use windows_sys::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
use windows_sys::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::UI::Shell::*;

/// A folder that Windows knows by number. Test copies can have their own.
pub fn folder(id: &GUID) -> Option<PathBuf> {
    #[cfg(feature = "testing")]
    if let Some(root) = std::env::var_os("ROOK_FOLDERS") {
        return Some(PathBuf::from(root).join(format!("{:08x}", id.data1)));
    }
    let mut p = null_mut();
    // SAFETY: Windows allocates the text, which is copied and freed.
    unsafe {
        let ok = SHGetKnownFolderPath(id, 0, null_mut(), &mut p) >= 0;
        let path = (ok && !p.is_null()).then(|| from_wide(p));
        CoTaskMemFree(p as *const c_void);
        path.map(PathBuf::from)
    }
}

unsafe fn from_wide(p: *const u16) -> String {
    let n = (0..).take_while(|i| *p.add(*i) != 0).count();
    String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
}

/// The number Windows gives your account.
fn account() -> Option<String> {
    let (mut token, mut space, mut size) = (null_mut(), [0u64; 32], 0);
    // SAFETY: the buffer is passed with its size and is aligned for what Windows writes into it.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let ok = GetTokenInformation(token, TokenUser, space.as_mut_ptr() as *mut c_void, 256, &mut size);
        CloseHandle(token);
        let mut text = null_mut();
        if ok == 0 || ConvertSidToStringSidW((*(space.as_ptr() as *const TOKEN_USER)).User.Sid, &mut text) == 0 {
            return None;
        }
        let s = from_wide(text);
        LocalFree(text as *mut c_void);
        Some(s)
    }
}

fn base32(data: &[u8]) -> String {
    let (mut out, mut bits, mut n) = (String::new(), 0u32, 0);
    for b in data {
        bits = bits << 8 | *b as u32;
        n += 8;
        while n >= 5 {
            n -= 5;
            out.push(b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"[(bits >> n & 31) as usize] as char);
        }
    }
    if n > 0 {
        out.push(b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"[(bits << (5 - n) & 31) as usize] as char);
    }
    out
}

/// The name Rook's windows give themselves. A shortcut with the same name is what Windows puts on the
/// taskbar when you pin a window. Without one it would pin the engine, which must never start by itself.
fn app_id() -> Option<String> {
    let (account, mut sum) = (account()?, [0u8; 16]);
    // SAFETY: both buffers are passed with their sizes.
    let ok = unsafe { BCryptHash(BCRYPT_MD5_ALG_HANDLE, null_mut(), 0, account.as_ptr() as *mut u8, account.len() as u32, sum.as_mut_ptr(), 16) };
    (ok == 0).then(|| format!("Rook.{}.profile.Default", base32(&sum)))
}

const LINK: GUID = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);
const I_LINK: GUID = GUID::from_u128(0x000214f9_0000_0000_c000_000000000046);
const I_FILE: GUID = GUID::from_u128(0x0000010b_0000_0000_c000_000000000046);
const I_STORE: GUID = GUID::from_u128(0x886d8eeb_8cf2_4446_8d02_cdba1dbdcf99);

#[repr(C)]
struct Key(GUID, u32);
/// A PROPVARIANT that holds a text.
#[repr(C)]
struct Text(u16, [u16; 3], *const u16, usize);

/// A Windows object, released when it goes out of scope.
struct Object(*mut c_void);
impl Object {
    /// The function at `n` in the object's table.
    unsafe fn at(&self, n: usize) -> *const c_void {
        *(*(self.0 as *const *const *const c_void)).add(n)
    }
    unsafe fn other(&self, id: &GUID) -> io::Result<Object> {
        let f: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT = std::mem::transmute(self.at(0));
        let mut o = null_mut();
        check(f(self.0, id, &mut o))?;
        Ok(Object(o))
    }
    unsafe fn set_text(&self, n: usize, text: &str) -> io::Result<()> {
        let f: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT = std::mem::transmute(self.at(n));
        check(f(self.0, wide(text).as_ptr()))
    }
}
impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: the third function of every Windows object releases it.
        unsafe {
            let f: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(self.at(2));
            f(self.0);
        }
    }
}

fn check(r: HRESULT) -> io::Result<()> {
    if r >= 0 { Ok(()) } else { Err(fail(format!("Windows said {r:08x}"))) }
}

unsafe fn new_link() -> io::Result<Object> {
    CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
    let mut o = null_mut();
    check(CoCreateInstance(&LINK, null_mut(), CLSCTX_INPROC_SERVER, &I_LINK, &mut o))?;
    Ok(Object(o))
}

/// Writes a shortcut to `exe`.
pub fn shortcut(file: &Path, exe: &Path, about: &str) -> io::Result<()> {
    std::fs::create_dir_all(file.parent().unwrap_or(Path::new("")))?;
    let path = exe.display().to_string();
    // SAFETY: the numbers are the places of these functions in IShellLinkW, IPropertyStore and IPersistFile,
    // and every text outlives its call.
    unsafe {
        let link = new_link()?;
        link.set_text(20, &path)?;
        link.set_text(7, about)?;
        link.set_text(9, &exe.parent().unwrap_or(exe).display().to_string())?;
        let icon: unsafe extern "system" fn(*mut c_void, PCWSTR, i32) -> HRESULT = std::mem::transmute(link.at(17));
        check(icon(link.0, wide(&path).as_ptr(), 0))?;
        if let Some(id) = app_id() {
            let store = link.other(&I_STORE)?;
            let set: unsafe extern "system" fn(*mut c_void, *const Key, *const Text) -> HRESULT = std::mem::transmute(store.at(6));
            let commit: unsafe extern "system" fn(*mut c_void) -> HRESULT = std::mem::transmute(store.at(7));
            let (key, id) = (Key(GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), 5), wide(id));
            check(set(store.0, &key, &Text(31, [0; 3], id.as_ptr(), 0)))?;
            check(commit(store.0))?;
        }
        let save: unsafe extern "system" fn(*mut c_void, PCWSTR, i32) -> HRESULT;
        let saver = link.other(&I_FILE)?;
        save = std::mem::transmute(saver.at(6));
        check(save(saver.0, wide(file).as_ptr(), 1))
    }
}

/// What a shortcut points to.
pub fn shortcut_target(file: &Path) -> Option<PathBuf> {
    // SAFETY: as above. The buffer is passed with its size.
    unsafe {
        let link = new_link().ok()?;
        let opener = link.other(&I_FILE).ok()?;
        let load: unsafe extern "system" fn(*mut c_void, PCWSTR, u32) -> HRESULT = std::mem::transmute(opener.at(5));
        check(load(opener.0, wide(file).as_ptr(), 0)).ok()?;
        let get: unsafe extern "system" fn(*mut c_void, *mut u16, i32, *mut c_void, u32) -> HRESULT = std::mem::transmute(link.at(3));
        let mut path = [0u16; 1024];
        check(get(link.0, path.as_mut_ptr(), 1024, null_mut(), 0)).ok()?;
        Some(from_wide(path.as_ptr()).into())
    }
}

/// Puts a key of the registry in its place. Test copies have a corner of their own.
fn key(path: &str) -> Vec<u16> {
    #[cfg(feature = "testing")]
    if std::env::var_os("ROOK_FOLDERS").is_some() {
        return wide(format!("Software\\RookTest\\{path}"));
    }
    wide(path)
}

pub fn set(path: &str, name: &str, value: &str) -> io::Result<()> {
    let v = wide(value);
    // SAFETY: all texts are zero-terminated and outlive the call.
    match unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key(path).as_ptr(), wide(name).as_ptr(), REG_SZ, v.as_ptr() as *const c_void, v.len() as u32 * 2) } {
        0 => Ok(()),
        e => Err(io::Error::from_raw_os_error(e as i32)),
    }
}

pub fn set_number(path: &str, name: &str, value: u32) -> io::Result<()> {
    // SAFETY: as above.
    match unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key(path).as_ptr(), wide(name).as_ptr(), REG_DWORD, &value as *const u32 as *const c_void, 4) } {
        0 => Ok(()),
        e => Err(io::Error::from_raw_os_error(e as i32)),
    }
}

pub fn get(path: &str, name: &str) -> Option<String> {
    let (mut space, mut size) = ([0u16; 2048], 4096u32);
    // SAFETY: the buffer is passed with its size, and Windows ends the text with a zero.
    unsafe {
        let ok = RegGetValueW(HKEY_CURRENT_USER, key(path).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, null_mut(), space.as_mut_ptr() as *mut c_void, &mut size) == 0;
        ok.then(|| from_wide(space.as_ptr()))
    }
}

pub fn remove(path: &str) {
    // SAFETY: as above.
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key(path).as_ptr()) };
}

fn remove_value(path: &str, name: &str) {
    // SAFETY: as above.
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key(path).as_ptr(), wide(name).as_ptr()) };
}

const PAGE: &str = "RookHTML";
const ENDINGS: [&str; 9] = [".htm", ".html", ".shtml", ".xht", ".xhtml", ".svg", ".webp", ".pdf", ".mht"];
const LISTED: &str = "Software\\RegisteredApplications";

/// Puts Rook on Windows' list of browsers. That alone changes nothing: you choose what opens your links.
pub fn list_as_browser(exe: &Path) -> io::Result<()> {
    let exe = exe.display();
    let (icon, open) = (format!("{exe},0"), format!("\"{exe}\" \"%1\""));
    let page = format!("Software\\Classes\\{PAGE}");
    set(&page, "", "Rook page")?;
    set(&page, "FriendlyTypeName", "Rook page")?;
    set(&format!("{page}\\DefaultIcon"), "", &icon)?;
    set(&format!("{page}\\Application"), "ApplicationName", "Rook")?;
    set(&format!("{page}\\Application"), "ApplicationIcon", &icon)?;
    set(&format!("{page}\\shell\\open\\command"), "", &open)?;
    let app = "Software\\Clients\\StartMenuInternet\\Rook";
    let can = format!("{app}\\Capabilities");
    set(app, "", "Rook")?;
    set(&format!("{app}\\DefaultIcon"), "", &icon)?;
    set(&format!("{app}\\shell\\open\\command"), "", &format!("\"{exe}\""))?;
    set(&can, "ApplicationName", "Rook")?;
    set(&can, "ApplicationIcon", &icon)?;
    set(&can, "ApplicationDescription", "A private, lightweight web browser")?;
    set(&format!("{can}\\StartMenu"), "StartMenuInternet", "Rook")?;
    for e in ENDINGS {
        set(&format!("{can}\\FileAssociations"), e, PAGE)?;
        set(&format!("Software\\Classes\\{e}\\OpenWithProgids"), PAGE, "")?;
    }
    for scheme in ["http", "https"] {
        set(&format!("{can}\\URLAssociations"), scheme, PAGE)?;
    }
    set(LISTED, "Rook", &can)?;
    tell_windows();
    Ok(())
}

/// Takes Rook off the list. Other programs' entries stay as they are.
pub fn unlist_as_browser() {
    remove(&format!("Software\\Classes\\{PAGE}"));
    remove("Software\\Clients\\StartMenuInternet\\Rook");
    for e in ENDINGS {
        remove_value(&format!("Software\\Classes\\{e}\\OpenWithProgids"), PAGE);
    }
    remove_value(LISTED, "Rook");
    tell_windows();
}

/// The program that Windows would start for Rook, if Rook is on the list.
pub fn listed() -> Option<PathBuf> {
    get(LISTED, "Rook")?;
    let open = get(&format!("Software\\Classes\\{PAGE}\\shell\\open\\command"), "")?;
    open.strip_prefix('"')?.split('"').next().map(PathBuf::from)
}

/// Whether your links open in Rook.
pub fn is_default() -> bool {
    get("Software\\Microsoft\\Windows\\Shell\\Associations\\UrlAssociations\\https\\UserChoice", "ProgId").as_deref() == Some(PAGE)
}

fn tell_windows() {
    // SAFETY: this message carries no data.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, null(), null()) };
}

/// Opens Windows' own page for choosing the default browser. No program may choose for you.
pub fn choose_default() {
    #[cfg(feature = "testing")]
    if std::env::var_os("ROOK_FOLDERS").is_some() {
        return;
    }
    // SAFETY: all texts are zero-terminated and outlive the call.
    unsafe { ShellExecuteW(null_mut(), wide("open").as_ptr(), wide("ms-settings:defaultapps?registeredAppUser=Rook").as_ptr(), null(), null(), 1) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_like_the_engines() {
        assert_eq!(base32(b"foobar"), "MZXW6YTBOI");
        let id = app_id().unwrap();
        assert!(id.starts_with("Rook.") && id.ends_with(".profile.Default") && id.len() == 5 + 26 + 16);
    }

    #[test]
    fn shortcuts_can_be_read_back() {
        let file = std::env::temp_dir().join(format!("rook-{}", std::process::id())).join("Rook.lnk");
        let exe = PathBuf::from("C:\\Windows\\System32\\cmd.exe");
        shortcut(&file, &exe, "Test").unwrap();
        assert_eq!(shortcut_target(&file).unwrap().to_string_lossy().to_lowercase(), exe.to_string_lossy().to_lowercase());
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }
}
