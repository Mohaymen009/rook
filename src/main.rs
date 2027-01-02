//! Rook: starts the browser engine with private settings and decides what it may connect to.
#![windows_subsystem = "windows"]
mod brand;
mod crypt;
mod engine;
mod fence;
mod guarded;
mod import;
mod lists;
mod pak;
mod profile;
mod server;
mod settings;
#[allow(dead_code)]
mod shell;
mod sqlite;
mod stream;
mod unlock;
mod update;
mod vault;

use lists::Lists;
use profile::{Mode, Route};
use settings::Store;
use std::ffi::OsStr;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vault::Vault;
use std::{fs, thread};

const PANEL_FILES: &[(&str, &[u8])] = &[
    ("manifest.json", include_bytes!("../panel/manifest.json")),
    ("panel.html", include_bytes!("../panel/panel.html")),
    ("panel.js", include_bytes!("../panel/panel.js")),
    ("setup.html", include_bytes!("../panel/setup.html")),
    ("setup.js", include_bytes!("../panel/setup.js")),
    ("settings.html", include_bytes!("../panel/settings.html")),
    ("settings.js", include_bytes!("../panel/settings.js")),
    ("import.html", include_bytes!("../panel/import.html")),
    ("import.js", include_bytes!("../panel/import.js")),
    ("accounts.js", include_bytes!("../panel/accounts.js")),
    ("ask.html", include_bytes!("../panel/ask.html")),
    ("ask.js", include_bytes!("../panel/ask.js")),
    ("stopped.html", include_bytes!("../panel/stopped.html")),
    ("stopped.js", include_bytes!("../panel/stopped.js")),
    ("stream.html", include_bytes!("../panel/stream.html")),
    ("stream.js", include_bytes!("../panel/stream.js")),
    ("style.css", include_bytes!("../panel/style.css")),
    ("scan.js", include_bytes!("../panel/scan.js")),
    ("guard.js", include_bytes!("../panel/guard.js")),
    ("common.js", include_bytes!("../panel/common.js")),
    ("icons.js", include_bytes!("../panel/icons.js")),
    ("font.woff2", include_bytes!("../panel/font.woff2")),
    ("icon.png", include_bytes!("../panel/icon.png")),
];
const PANEL_ID: &str = include_str!("../panel/id.txt");
const TOR_PAGE: &str = include_str!("../panel/tor.html");
const ALLOW_FILE: &str = "allowed.txt";
const RESTORE: &str = "--restore-last-session";

pub fn fail(what: impl Into<String>) -> io::Error {
    io::Error::other(what.into())
}

pub fn root() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default()
}

/// Your data: next to the program when a `data` folder or `portable.txt` is there, otherwise in your
/// Windows account.
fn data() -> PathBuf {
    let here = root().join("data");
    if here.is_dir() || root().join("portable.txt").exists() {
        return here;
    }
    std::env::var_os("LOCALAPPDATA").map_or(here, |p| PathBuf::from(p).join("Rook").join("data"))
}

pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

fn random_hex() -> io::Result<String> {
    Ok(crypt::random::<16>()?.iter().map(|x| format!("{x:02x}")).collect())
}

/// True if this is the only Rook running on this folder. Windows releases the name when we exit.
fn claim() -> bool {
    use windows_sys::Win32::{Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS}, System::Threading::CreateMutexW};
    let name = format!("Local\\Rook-{}", root().to_string_lossy().to_lowercase().replace('\\', "/"));
    // SAFETY: `name` is a zero-terminated string that outlives the call. The handle is only kept, on purpose,
    // when the name is ours. Kept by a Rook that is waiting, it would never become free.
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, wide(name).as_ptr());
        let taken = GetLastError() == ERROR_ALREADY_EXISTS;
        if taken && !handle.is_null() {
            CloseHandle(handle);
        }
        !handle.is_null() && !taken
    }
}

/// True if the engine on this folder has a window, so it can take an address. While it starts or ends it has none.
fn has_window(dir: &Path) -> bool {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe extern "system" fn look(window: HWND, wanted: LPARAM) -> i32 {
        let (wanted, mut owner) = (&mut *(wanted as *mut (u32, bool)), 0);
        GetWindowThreadProcessId(window, &mut owner);
        wanted.1 |= owner == wanted.0 && IsWindowVisible(window) != 0;
        !wanted.1 as i32
    }
    let mut wanted = (0u32, false);
    // SAFETY: the texts are zero-terminated, and `wanted` outlives the call that hands it to `look`.
    unsafe {
        // The engine listens for addresses in a hidden window with the folder as its name.
        let ear = FindWindowExW(HWND_MESSAGE, std::ptr::null_mut(), wide("Chrome_MessageWindow").as_ptr(), wide(dir).as_ptr());
        if !ear.is_null() && GetWindowThreadProcessId(ear, &mut wanted.0) != 0 {
            EnumWindows(Some(look), &mut wanted as *mut _ as LPARAM);
        }
    }
    wanted.1
}

/// Another Rook has this folder. Hands it the addresses once its browser can take them, and returns true.
/// Returns false if that Rook was just ending, so this one takes its place.
fn pass_on(dir: &Path, urls: &[String]) -> io::Result<bool> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        if has_window(dir) || (in_use(dir) && start.elapsed() > Duration::from_secs(10)) {
            return launch(dir, Mode::Normal, urls).map(|_| true);
        }
        if claim() {
            return Ok(false);
        }
        thread::sleep(Duration::from_millis(50));
    }
    // The first Rook is still asking for the password.
    Ok(true)
}

fn tell(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION};
    // SAFETY: both strings are zero-terminated and outlive the call.
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("Rook").as_ptr(), MB_ICONINFORMATION) };
}

/// Private and streaming windows use the same files, and an update can't replace those while they are open.
pub fn others_open() -> bool {
    in_use(&data().join("stream")) || fs::read_dir(private_root()).into_iter().flatten().flatten().any(|e| in_use(&e.path()))
}

/// A newer setup program that `update` downloaded. It takes over, and opens Rook again.
fn hand_over() -> io::Result<bool> {
    let setup = update::setup();
    if !setup.exists() || others_open() {
        return Ok(false);
    }
    // It deletes itself as soon as the new version starts, so a failed update isn't tried forever.
    let once = setup.with_extension("run.exe");
    let _ = fs::remove_file(&once);
    fs::rename(&setup, &once)?;
    Command::new(once).args(["--update", "--open", "--dir"]).arg(root()).spawn()?;
    Ok(true)
}

pub fn open_self(what: &[&str]) -> io::Result<()> {
    Command::new(std::env::current_exe()?).args(what).spawn().map(|_| ())
}

pub fn allow_host(host: &str) -> io::Result<()> {
    let file = data().join(ALLOW_FILE);
    if fs::read_to_string(&file).unwrap_or_default().lines().any(|l| l == host) {
        return Ok(());
    }
    writeln!(fs::OpenOptions::new().create(true).append(true).open(file)?, "{host}")
}

fn lock_file(dir: &Path) -> PathBuf {
    dir.join("lockfile")
}

/// The engine holds this file for as long as it runs, and Windows deletes it when the engine ends.
/// Reading it is always allowed, so only a refused write shows that it is held.
fn in_use(dir: &Path) -> bool {
    match fs::OpenOptions::new().write(true).open(lock_file(dir)) {
        Ok(_) => false,
        Err(e) => e.kind() != io::ErrorKind::NotFound,
    }
}

fn wait_until_started(dir: &Path) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        if in_use(dir) {
            return true;
        }
        thread::sleep(Duration::from_millis(50));
    }
    false
}

fn wait_until_closed(dir: &Path) {
    while in_use(dir) {
        thread::sleep(Duration::from_secs(1));
    }
}

/// Waits like the one above, and meanwhile keeps the sign-in key out of the browser's files and
/// other programs out of its memory. `pid` is 0 for a browser that was running before Rook.
fn guard_until_closed(dir: &Path, vault: &Vault, pid: u32) {
    let (state, start) = (dir.join("Local State"), Instant::now());
    // The engine reads its key before it starts its helpers: the crash handler, graphics and network.
    let mut has_read = pid == 0;
    while in_use(dir) {
        let young = start.elapsed() < Duration::from_secs(20);
        if pid != 0 && (young || start.elapsed().as_secs() % 5 == 0) {
            has_read |= fence::children(pid) >= 3 && start.elapsed() > Duration::from_secs(4);
        }
        if has_read {
            let _ = vault.take_out(&state);
        }
        thread::sleep(Duration::from_secs(1));
    }
    let _ = vault.take_out(&state);
}

fn launch(dir: &Path, mode: Mode, urls: &[String]) -> io::Result<u32> {
    if !in_use(dir) {
        // Only a power cut leaves this behind. Gone, it can't be mistaken for a running engine.
        let _ = fs::remove_file(lock_file(dir));
    }
    let engine = if mode == Mode::Stream { stream::dir() } else { engine::dir() };
    let mut c = Command::new(engine.join("chrome.exe"));
    c.arg(format!("--user-data-dir={}", dir.display())).arg("--no-default-browser-check");
    match mode {
        Mode::Normal => {
            c.arg(format!("--load-extension={}", data().join("panel").display()));
        }
        Mode::Private | Mode::Tor => {
            c.args(["--incognito", "--no-first-run"]);
        }
        // A window with nothing around the page, like a program of its own.
        Mode::Stream => {
            c.arg("--no-first-run").args(urls.first().map(|u| format!("--app={u}")));
        }
    }
    #[cfg(feature = "testing")]
    if let Ok(extra) = std::env::var(if mode == Mode::Stream { "ROOK_STREAM_SWITCHES" } else { "ROOK_SWITCHES" }) {
        c.args(extra.split_whitespace());
    }
    let child = c.args(if mode == Mode::Stream { &[] } else { urls }).spawn()?;
    fence::process(child.as_raw_handle() as _);
    Ok(child.id())
}

/// Asks the engine's windows to close the way Windows does when it shuts down.
/// The engine then saves every open tab and skips "are you sure" questions.
fn close_engine(pid: u32) {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe extern "system" fn ask(window: HWND, pid: LPARAM) -> i32 {
        let mut owner = 0;
        GetWindowThreadProcessId(window, &mut owner);
        if owner as LPARAM == pid && IsWindowVisible(window) != 0 {
            let (app, mut answer) = (ENDSESSION_CLOSEAPP as LPARAM, 0);
            SendMessageTimeoutW(window, WM_QUERYENDSESSION, 0, app, SMTO_ABORTIFHUNG, 3000, &mut answer);
            SendMessageTimeoutW(window, WM_ENDSESSION, 1, app, SMTO_ABORTIFHUNG, 3000, &mut answer);
        }
        1
    }
    // SAFETY: `ask` has the signature Windows expects and only uses what it is handed.
    unsafe { EnumWindows(Some(ask), pid as LPARAM) };
}

pub fn restart(state: &Arc<server::State>) -> io::Result<()> {
    let pid = state.engine_pid.load(SeqCst);
    if pid == 0 {
        return Err(fail("Close every window, then open Rook again."));
    }
    state.restart.store(true, SeqCst);
    thread::spawn(move || {
        // Lets the answer to this request reach the page first.
        thread::sleep(Duration::from_millis(150));
        close_engine(pid);
    });
    Ok(())
}

/// The open tabs, while the setup program puts a new Rook in place. Readable only for this Windows account,
/// and deleted as soon as the new one starts.
fn tabs_file() -> PathBuf {
    data().join("tabs.bin")
}
const TABS: &[u8] = b"Rook tabs";

fn keep_tabs(state: &server::State) -> io::Result<()> {
    match state.windows.lock().unwrap().as_ref() {
        Some(w) => profile::write(&tabs_file(), &crypt::windows_seal(w.to_string().as_bytes(), TABS, false)?),
        None => Ok(()),
    }
}

fn take_tabs() -> Option<serde_json::Value> {
    let sealed = fs::read(tabs_file()).ok()?;
    let _ = fs::remove_file(tabs_file());
    serde_json::from_slice(&crypt::windows_seal(&sealed, TABS, true).ok()?).ok()
}

pub fn rules() -> io::Result<Lists> {
    let mut list = engine::blocklist()?;
    if !Store::new(&data()).on("danger") {
        list.danger.clear();
    }
    for h in fs::read_to_string(data().join(ALLOW_FILE)).unwrap_or_default().lines().filter(|h| lists::is_address(h)) {
        list.permit(h);
    }
    Ok(list)
}

/// Builds the script with the block lists next to everything else, so that the browser needn't wait for it to
/// start. Its first connections do wait: the lock is only given back once the script is there.
fn build_rules(state: &Arc<server::State>) {
    let (state, (ready, locked)) = (state.clone(), std::sync::mpsc::channel());
    thread::spawn(move || {
        let mut pac = state.pac.lock().unwrap();
        let _ = ready.send(());
        // Without lists nothing may connect, rather than everything.
        *pac = rules().map_or_else(|_| lists::nothing(state.port), |l| l.pac(state.port));
    });
    let _ = locked.recv();
}

fn make_state(port: u16, token: String, vault: Option<Arc<Vault>>) -> Arc<server::State> {
    Arc::new(server::State {
        port,
        pac: Default::default(),
        token,
        panel_id: PANEL_ID.trim().into(),
        store: Store::new(&data()),
        vault,
        engine_pid: Default::default(),
        restart: Default::default(),
        windows: Default::default(),
        password_file: Default::default(),
        blocked: Default::default(),
    })
}

fn pac_url(s: &server::State) -> String {
    format!("http://127.0.0.1:{}/{}/pac", s.port, s.token)
}

fn write_panel(s: &server::State) -> io::Result<()> {
    let dir = data().join("panel");
    fs::create_dir_all(&dir)?;
    for (name, body) in PANEL_FILES {
        fs::write(dir.join(name), body)?;
    }
    let at = serde_json::json!({ "at": format!("http://127.0.0.1:{}/{}", s.port, s.token) });
    fs::write(dir.join("address.json"), at.to_string())
}

/// Asks for the password if there is one. False means the window was closed.
fn open_vault(vault: &Vault) -> io::Result<bool> {
    if vault.closed() {
        match unlock::ask(&|password| vault.unlock(password).unwrap_or(false)) {
            unlock::Answer::Opened => {}
            unlock::Answer::Forget => vault.forget()?,
            unlock::Answer::Quit => return Ok(false),
        }
    }
    Ok(true)
}

fn normal(urls: &[String]) -> io::Result<()> {
    let dir = data().join("profile");
    if !claim() && pass_on(&dir, urls)? {
        return Ok(());
    }
    fs::create_dir_all(data())?;
    let vault = Arc::new(Vault::open(data().join("key.json"))?);
    let mut running = in_use(&dir);
    if !running {
        if hand_over()? {
            return Ok(());
        }
        update::tidy();
        engine::apply_waiting()?;
        if !dir.join("Default").join("Preferences").exists() {
            // Without its memory this is a new browser, so the first question is asked again.
            let _ = fs::remove_file(data().join("settings.json"));
        }
        if !open_vault(&vault)? {
            return Ok(());
        }
    }
    clean_private();
    if !running {
        import::clean(&data());
    }

    // The address stays the same between starts, so a browser left running can find Rook again.
    let session_file = data().join("session.txt");
    let session = fs::read_to_string(&session_file).unwrap_or_default();
    let mut words = session.split_whitespace();
    let saved = words.next().and_then(|p| p.parse::<u16>().ok()).zip(words.next().map(String::from));
    let old = saved.and_then(|(port, token)| TcpListener::bind(("127.0.0.1", port)).ok().map(|l| (l, token)));
    let (listener, token) = match old {
        Some(x) => x,
        None if running => return Err(fail("Rook lost contact with its open windows. Close them and open Rook again.")),
        None => (TcpListener::bind(("127.0.0.1", 0))?, random_hex()?),
    };
    let port = listener.local_addr()?.port();
    profile::write(&session_file, format!("{port} {token}").as_bytes())?;

    let state = make_state(port, token, Some(vault.clone()));
    build_rules(&state);
    let shared = state.clone();
    thread::spawn(move || server::serve(listener, shared));
    update::keep_looking();
    let mut open = urls.to_vec();
    if let Some(tabs) = take_tabs().filter(|_| !running && state.store.chosen()) {
        // This is the new version, after you pressed "Restart now" in the old one.
        *state.windows.lock().unwrap() = Some(tabs);
        if !state.store.clears_history()? {
            open.insert(0, RESTORE.into());
        }
    }
    let mut again = false;
    loop {
        let asking = !state.store.chosen();
        if !running {
            write_panel(&state)?;
            import::apply(&data(), &dir.join("Default"), vault.secret())?;
            profile::prepare(&dir, Mode::Normal, Route::Rules(&pac_url(&state)), &format!("http://127.0.0.1:{port}"), &state.panel_id, &state.store, Some(&vault))?;
            if again {
                // Changed settings or newly allowed sites.
                build_rules(&state);
            }
        }
        let pid = launch(&dir, Mode::Normal, &open)?;
        // A browser that was already running has another number, which isn't known here.
        state.engine_pid.store(if running { 0 } else { pid }, SeqCst);
        if !wait_until_started(&dir) {
            return Err(fail("The browser didn't start."));
        }
        guard_until_closed(&dir, &vault, state.engine_pid.load(SeqCst));
        if !state.restart.swap(false, SeqCst) {
            break;
        }
        if update::setup().exists() && !others_open() {
            if !asking {
                keep_tabs(&state)?;
            }
            if hand_over()? {
                break;
            }
        }
        (running, again) = (false, true);
        if !open_vault(&vault)? {
            break;
        }
        if state.store.clears_history()? {
            // That also cleared the list of open tabs, so the panel reopens them all from `state.windows`.
            open.clear();
        } else {
            // After the first question there is nothing to bring back but the question itself.
            if !asking {
                open = vec![RESTORE.into()];
            }
        }
        engine::apply_waiting()?;
    }
    update::stop();
    while stream::busy() {
        thread::sleep(Duration::from_secs(1));
    }
    Ok(())
}

fn private_root() -> PathBuf {
    data().join("private")
}

fn wipe(dir: &Path) {
    for _ in 0..40 {
        if fs::remove_dir_all(dir).is_ok() || !dir.exists() {
            return;
        }
        thread::sleep(Duration::from_millis(250));
    }
}

/// Removes what a crash or power cut left behind. Folders in use, or made in the last minute, stay.
fn clean_private() {
    for e in fs::read_dir(private_root()).into_iter().flatten().flatten() {
        let fresh = e.metadata().and_then(|m| m.created()).ok().and_then(|t| t.elapsed().ok()).is_none_or(|a| a < Duration::from_secs(60));
        if !fresh && !in_use(&e.path()) {
            let _ = fs::remove_dir_all(e.path());
        }
    }
}

fn speaks_socks(port: u16) -> bool {
    let wait = Duration::from_secs(1);
    let Ok(mut s) = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), wait) else { return false };
    let mut reply = [0u8; 2];
    s.set_read_timeout(Some(wait)).is_ok() && s.write_all(&[5, 1, 0]).is_ok() && s.read_exact(&mut reply).is_ok() && reply == [5, 0]
}

fn throwaway(mode: Mode, urls: &[String]) -> io::Result<()> {
    if !engine::dir().exists() {
        engine::apply_waiting()?;
    }
    clean_private();
    let dir = private_root().join(random_hex()?);
    let mut urls = urls.to_vec();
    let store = Store::new(&data());
    let result = (|| {
        if mode == Mode::Tor {
            // 9150 is Tor Browser, 9050 is Tor on its own.
            let port = [9150, 9050].into_iter().find(|p| speaks_socks(*p)).ok_or_else(|| fail("Tor isn't running. Open Tor Browser, then try again."))?;
            profile::prepare(&dir, mode, Route::Socks(port), "", "", &store, None)?;
            let page = dir.join("tor.html");
            fs::write(&page, TOR_PAGE)?;
            urls.insert(0, page.display().to_string());
        } else {
            let listener = TcpListener::bind(("127.0.0.1", 0))?;
            let state = make_state(listener.local_addr()?.port(), random_hex()?, None);
            build_rules(&state);
            profile::prepare(&dir, mode, Route::Rules(&pac_url(&state)), "", "", &store, None)?;
            thread::spawn(move || server::serve(listener, state));
        }
        launch(&dir, mode, &urls)?;
        if !wait_until_started(&dir) {
            return Err(fail("The browser didn't start."));
        }
        wait_until_closed(&dir);
        Ok(())
    })();
    wipe(&dir);
    result
}

/// Opens a page in the streaming window. The program that started the window stays to guard its sign-in key.
fn streaming(urls: &[String]) -> io::Result<()> {
    let urls = urls.get(..1).filter(|u| stream::is_address(&u[0])).ok_or_else(|| fail("The streaming window needs an address."))?;
    let dir = data().join("stream");
    if !in_use(&dir) {
        stream::apply_waiting()?;
    }
    if !stream::ready() {
        return Err(fail("The streaming window isn\u{2019}t set up yet."));
    }
    if in_use(&dir) {
        return launch(&dir, Mode::Stream, urls).map(|_| ());
    }
    fs::create_dir_all(&dir)?;
    let vault = Vault::open(data().join("stream-key.json"))?;
    // No address of Rook's here: Helium's own server says where the video component is.
    profile::prepare(&dir, Mode::Stream, Route::System, "", "", &Store::new(&data()), Some(&vault))?;
    let pid = launch(&dir, Mode::Stream, urls)?;
    if !wait_until_started(&dir) {
        return Err(fail("The streaming window didn\u{2019}t open."));
    }
    guard_until_closed(&dir, &vault, pid);
    if stream::is_old() {
        // Without a connection the old one stays, and this is tried again the next time.
        let _ = stream::get();
    }
    Ok(())
}

fn main() {
    fence::myself();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (command, rest) = match args.first().map(String::as_str) {
        Some(c @ ("private" | "tor" | "stream" | "install" | "update" | "rules")) => (c, &args[1..]),
        _ => ("", &args[..]),
    };
    // Addresses only. A link must not be able to switch engine options on.
    let urls: Vec<String> = rest.iter().filter(|a| !a.starts_with('-') && !a.starts_with('/')).cloned().collect();
    let quiet = matches!(command, "install" | "update" | "rules");
    let result = match command {
        "private" => throwaway(Mode::Private, &urls),
        "tor" => throwaway(Mode::Tor, &urls),
        "stream" => streaming(&urls),
        "install" => match rest.first() {
            Some(source) => engine::install(Path::new(source)).and_then(|_| engine::apply_waiting()),
            None => Err(fail("install needs the folder or zip of an untouched engine")),
        },
        "update" => update::now().map(|note| println!("{note}")),
        "rules" => engine::blocklist().map(|l| println!("{}", l.pac(1))),
        _ => normal(&urls),
    };
    if let Err(e) = result {
        if quiet {
            eprintln!("{e}");
        } else {
            tell(&e.to_string());
        }
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn sees_a_running_engine() {
        let dir = std::env::temp_dir().join(format!("rook-lock-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert!(!in_use(&dir));
        // The way Chromium opens it: others may read, nobody else may write.
        let held = fs::OpenOptions::new().write(true).create(true).truncate(true).share_mode(1).open(lock_file(&dir)).unwrap();
        assert!(in_use(&dir));
        drop(held);
        assert!(!in_use(&dir));
        fs::remove_dir_all(dir).unwrap();
    }
}
