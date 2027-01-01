//! Rook's setup program. The same file also updates and removes Rook.
//!
//!   RookSetup.exe [--silent] [--dir FOLDER] [--no-desktop] [--no-start-menu] [--list-as-browser] [--update] [--open]
//!   uninstall.exe [--silent] [--delete-data]
#![windows_subsystem = "windows"]
#[path = "../src/shell.rs"]
#[allow(dead_code)]
mod shell;
mod work;

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Mutex};
use std::{fs, io, thread};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::{FillModeAlternate, GdipAddPathArc, GdipClosePathFigure, GdipCreateFromHDC, GdipCreatePath, GdipCreatePen1, GdipCreateSolidFill, GdipDeleteBrush, GdipDeleteGraphics, GdipDeletePath, GdipDeletePen, GdipDrawLine, GdipDrawPath, GdipFillPath, GdipSetSmoothingMode, GdiplusStartup, GdiplusStartupInput, GpBrush, GpGraphics, SmoothingModeAntiAlias, UnitPixel};
use windows_sys::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_NOFOCUSRECT};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use work::{Plan, Progress};

pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}
pub fn fail(what: impl Into<String>) -> io::Error {
    io::Error::other(what.into())
}

/// Colours of Rook's setup pages, as 0xRRGGBB.
const SURFACE: u32 = 0x151932;
const GLOW: u32 = 0x232b5e;
const TEXT: u32 = 0xe3e6f2;
const DIM: u32 = 0x9aa5d2;
const FIELD: u32 = 0x2a3157;
const SOFT: u32 = 0x2b335e;
const MAIN: u32 = 0x3450d1;
const WARN: u32 = 0xffb4ab;

type Area = (i32, i32, i32, i32);
const SIZE: (i32, i32) = (600, 470);
/// The height of the buttons at the bottom.
const LOW: i32 = 400;
const LEFT: i32 = 48;
const WIDE: i32 = SIZE.0 - 2 * LEFT;
const PLACE: Area = (LEFT, 196, WIDE - 104, 42);
const BAR: Area = (LEFT, 214, WIDE, 8);

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Install,
    Working,
    Done,
    Failed,
    Remove,
    Removed,
}

// The numbers of the controls. The first three are the buttons at the bottom.
const YES: usize = 1;
const NO: usize = 2;
const MORE: usize = 3;
const CHANGE: usize = 4;
const TICKS: usize = 5;
const TICK_COUNT: usize = 3;
const EDIT: usize = TICKS + TICK_COUNT;
const FINISHED: u32 = WM_APP + 1;

struct Window {
    scale: f32,
    page: Page,
    removing: bool,
    plan: Plan,
    /// Whether the box below was ticked. What they mean depends on the page.
    ticks: [bool; TICK_COUNT],
    controls: [HWND; EDIT + 1],
    fonts: [HFONT; 4],
    field: HBRUSH,
    icon: HICON,
    hover: usize,
    note: String,
    open_after: bool,
    progress: Arc<Progress>,
    result: Arc<Mutex<Option<io::Result<()>>>>,
}

fn gdi(c: u32) -> COLORREF {
    (c & 0xff) << 16 | (c & 0xff00) | c >> 16
}

fn mix(a: u32, b: u32, part: f32) -> u32 {
    let one = |s: u32| ((a >> s & 0xff) as f32 + ((b >> s & 0xff) as f32 - (a >> s & 0xff) as f32) * part) as u32;
    one(16) << 16 | one(8) << 8 | one(0)
}

impl Window {
    fn px(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }

    fn words(&self) -> (String, String) {
        let old = work::installed_at().is_some() || self.plan.dir.join("rook.exe").exists();
        let (title, text) = match self.page {
            Page::Install if old => ("Update Rook", format!("Version {}. Your bookmarks, passwords and settings stay.", work::VERSION)),
            Page::Install => ("Install Rook", format!("A private, lightweight browser. Version {}.", work::VERSION)),
            Page::Working if self.removing => ("Removing Rook", String::new()),
            Page::Working if self.plan.update => ("Updating Rook", "Rook opens again when it\u{2019}s done.".into()),
            Page::Working => ("Installing Rook", "This takes less than a minute.".into()),
            Page::Done => ("Rook is ready", match (self.plan.desktop, self.plan.start) {
                (true, _) => "You\u{2019}ll find it on your desktop.".into(),
                (_, true) => "You\u{2019}ll find it in the Start menu.".into(),
                _ => format!("It\u{2019}s in {}.", self.plan.dir.display()),
            }),
            Page::Failed if self.removing => ("Rook couldn\u{2019}t be removed", self.note.clone()),
            Page::Failed => ("Rook couldn\u{2019}t be installed", self.note.clone()),
            Page::Remove => ("Remove Rook?", "This removes the program and its shortcuts from your PC.".into()),
            Page::Removed => ("Rook is removed", self.note.clone()),
        };
        (title.into(), text)
    }

    fn labels(&self) -> [&'static str; 3] {
        match self.page {
            Page::Install => [if self.words().0 == "Update Rook" { "Update" } else { "Install" }, "Cancel", ""],
            Page::Working => ["", if self.removing { "" } else { "Cancel" }, ""],
            Page::Done => ["Open Rook", "Close", if self.plan.list { "Choose default browser" } else { "" }],
            Page::Failed => ["Try again", "Close", ""],
            Page::Remove => ["Remove", "Cancel", ""],
            Page::Removed => ["Close", "", ""],
        }
    }

    fn boxes(&self) -> Vec<(&'static str, &'static str)> {
        match self.page {
            Page::Install => vec![
                ("Shortcut on the desktop", ""),
                ("Shortcut in the Start menu", ""),
                ("Let me open links and web pages with Rook", "Adds Rook to Windows\u{2019} list of browsers. Your default browser stays the same until you change it."),
            ],
            Page::Remove => vec![("Also delete my bookmarks, history, passwords and settings", "They can\u{2019}t be brought back.")],
            _ => vec![],
        }
    }

    unsafe fn round(&self, g: *mut GpGraphics, (x, y, w, h): (f32, f32, f32, f32), radius: f32, colour: u32, line: bool) {
        let (mut path, d) = (null_mut(), (radius * 2.0).min(w).min(h));
        GdipCreatePath(FillModeAlternate, &mut path);
        for (cx, cy, from) in [(x, y, 180.0), (x + w - d, y, 270.0), (x + w - d, y + h - d, 0.0), (x, y + h - d, 90.0)] {
            GdipAddPathArc(path, cx, cy, d, d, from, 90.0);
        }
        GdipClosePathFigure(path);
        if line {
            let mut pen = null_mut();
            GdipCreatePen1(0xff00_0000 | colour, 1.6 * self.scale, UnitPixel, &mut pen);
            GdipDrawPath(g, pen, path);
            GdipDeletePen(pen);
        } else {
            let mut brush = null_mut();
            GdipCreateSolidFill(0xff00_0000 | colour, &mut brush);
            GdipFillPath(g, brush as *mut GpBrush, path);
            GdipDeleteBrush(brush as *mut GpBrush);
        }
        GdipDeletePath(path);
    }

    unsafe fn write(&self, dc: HDC, text: &str, (x, y, w, h): Area, font: usize, colour: u32, how: DRAW_TEXT_FORMAT) {
        let mut r = RECT { left: x, top: y, right: x + w, bottom: y + h };
        let mut t = wide(text);
        SelectObject(dc, self.fonts[font]);
        SetTextColor(dc, gdi(colour));
        SetBkMode(dc, TRANSPARENT as i32);
        DrawTextW(dc, t.as_mut_ptr(), -1, &mut r, how | DT_NOPREFIX);
    }

    fn scaled(&self, (x, y, w, h): Area) -> Area {
        (self.px(x), self.px(y), self.px(w), self.px(h))
    }
    fn exact(&self, (x, y, w, h): Area) -> (f32, f32, f32, f32) {
        let a = self.scaled((x, y, w, h));
        (a.0 as f32, a.1 as f32, a.2 as f32, a.3 as f32)
    }

    /// Everything except the buttons: the same slow bars as the pages of Rook's own setup, and the texts.
    unsafe fn scene(&self, dc: HDC) {
        let (w, h) = (self.px(SIZE.0), self.px(SIZE.1));
        for i in 0..9 {
            let (from, to) = (w * i / 9, w * (i + 1) / 9);
            let shift = (i * 37 % 52) as f32 / 52.0;
            for y in (0..h).step_by(2) {
                let wave = ((y as f32 / h as f32 * 1.25 + shift) * std::f32::consts::TAU).sin() * 0.5 + 0.5;
                SetDCBrushColor(dc, gdi(mix(SURFACE, GLOW, wave * wave * 0.75)));
                FillRect(dc, &RECT { left: from, top: y, right: to, bottom: y + 2 }, GetStockObject(DC_BRUSH) as HBRUSH);
            }
        }
        DrawIconEx(dc, self.px(LEFT), self.px(40), self.icon, self.px(56), self.px(56), 0, null_mut(), DI_NORMAL);
        let (title, text) = self.words();
        self.write(dc, &title, self.scaled((LEFT - 1, 112, WIDE, 40)), 0, TEXT, DT_SINGLELINE);
        let lines = if self.page == Page::Install { 24 } else { 130 };
        let colour = if self.page == Page::Failed { WARN } else { DIM };
        if self.page == Page::Working {
            self.write(dc, &text, self.scaled((LEFT, 156, WIDE, lines)), 1, DIM, DT_SINGLELINE);
        } else {
            self.write(dc, &text, self.scaled((LEFT, 156, WIDE, lines)), 1, colour, DT_WORDBREAK);
        }
        let mut g = null_mut();
        GdipCreateFromHDC(dc, &mut g);
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        if self.page == Page::Install {
            self.round(g, self.exact(PLACE), 13.0 * self.scale, FIELD, false);
        }
        if self.page == Page::Working {
            let (x, y, w, h) = self.exact(BAR);
            self.round(g, (x, y, w, h), h / 2.0, FIELD, false);
            let part = self.progress.done.load(SeqCst) as f32 / 1000.0;
            self.round(g, (x, y, (w * part).max(h), h), h / 2.0, 0x8fa2ff, false);
        }
        GdipDeleteGraphics(g);
        if self.page == Page::Install {
            self.write(dc, "Free software, GPL 3.0", self.scaled((SIZE.0 - LEFT - 200, LOW, 200, 38)), 2, DIM, DT_SINGLELINE | DT_RIGHT | DT_VCENTER);
        }
    }

    /// Runs `draw` on a sheet in memory, then shows the part that is asked for. Nothing flickers that way.
    unsafe fn through_sheet(&self, to: HDC, (x, y, w, h): Area, draw: impl FnOnce(HDC)) {
        let dc = CreateCompatibleDC(to);
        let sheet = CreateCompatibleBitmap(to, self.px(SIZE.0), self.px(SIZE.1));
        let old = SelectObject(dc, sheet);
        self.scene(dc);
        draw(dc);
        BitBlt(to, 0, 0, w, h, dc, x, y, SRCCOPY);
        SelectObject(dc, old);
        DeleteObject(sheet);
        DeleteDC(dc);
    }

    unsafe fn draw_control(&self, d: &DRAWITEMSTRUCT) {
        let id = d.CtlID as usize;
        // A box of the page before this one can still be asked to draw itself on its way out.
        let about = self.boxes().get(id.wrapping_sub(TICKS)).copied();
        if id >= TICKS && about.is_none() {
            return;
        }
        let area = self.scaled(self.area(id));
        let (x, y, w, h) = (area.0 as f32, area.1 as f32, area.2 as f32, area.3 as f32);
        let over = self.hover == id;
        let focus = d.itemState & ODS_FOCUS != 0 && d.itemState & ODS_NOFOCUSRECT == 0;
        self.through_sheet(d.hDC, area, |dc| {
            let mut g = null_mut();
            GdipCreateFromHDC(dc, &mut g);
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            if id >= TICKS {
                let (on, side) = (self.ticks[id - TICKS], 20.0 * self.scale);
                let r = (x + self.scale, y + 2.0 * self.scale, side, side);
                self.round(g, r, 6.0 * self.scale, if on { MAIN } else { FIELD }, false);
                if focus || over || !on {
                    self.round(g, r, 6.0 * self.scale, if focus { TEXT } else if over { DIM } else { 0x59639a }, true);
                }
                if on {
                    let mut pen = null_mut();
                    GdipCreatePen1(0xffff_ffff, 2.2 * self.scale, UnitPixel, &mut pen);
                    let at = |px: f32, py: f32| (r.0 + px * self.scale, r.1 + py * self.scale);
                    let (a, b, c) = (at(5.0, 10.5), at(8.6, 14.0), at(15.0, 6.6));
                    GdipDrawLine(g, pen, a.0, a.1, b.0, b.1);
                    GdipDrawLine(g, pen, b.0, b.1, c.0, c.1);
                    GdipDeletePen(pen);
                }
            } else {
                let colour = match (id, over) { (YES, false) => MAIN, (YES, true) => 0x4363e6, (_, false) => SOFT, _ => 0x3a447a };
                let radius = if id == CHANGE { 13.0 * self.scale } else { h / 2.0 };
                self.round(g, (x, y, w, h), radius, colour, false);
                if focus {
                    self.round(g, (x + 1.5, y + 1.5, w - 3.0, h - 3.0), radius, TEXT, true);
                }
            }
            GdipDeleteGraphics(g);
            if id >= TICKS {
                let (label, note) = about.unwrap_or_default();
                let (left, rest) = (area.0 + self.px(32), area.2 - self.px(32));
                self.write(dc, label, (left, area.1, rest, self.px(24)), 1, TEXT, DT_SINGLELINE | DT_VCENTER);
                self.write(dc, note, (left, area.1 + self.px(24), rest, self.px(40)), 2, DIM, DT_WORDBREAK);
            } else {
                let label = if id == CHANGE { "Change" } else { self.labels()[id - YES] };
                self.write(dc, label, area, 3, if id == YES { 0xffffff } else { TEXT }, DT_SINGLELINE | DT_CENTER | DT_VCENTER);
            }
        });
    }

    /// Where a control goes on this page.
    fn area(&self, id: usize) -> Area {
        match id {
            CHANGE => (PLACE.0 + PLACE.2 + 8, PLACE.1, 96, PLACE.3),
            EDIT => (PLACE.0 + 16, PLACE.1 + 11, PLACE.2 - 32, 20),
            TICKS.. => {
                let (top, i) = (if self.page == Page::Install { 254 } else { 204 }, (id - TICKS) as i32);
                let note = self.boxes().get(id - TICKS).is_some_and(|b| !b.1.is_empty());
                (LEFT, top + i * 31, WIDE, if note { 62 } else { 26 })
            }
            _ => {
                let width = |t: &str| if t.is_empty() { 0 } else { t.chars().count() as i32 * 8 + 44 };
                let before: i32 = self.labels()[..id - YES].iter().map(|t| width(t)).filter(|w| *w > 0).map(|w| w + 8).sum();
                (LEFT + before, LOW, width(self.labels()[id - YES]), 38)
            }
        }
    }

    unsafe fn show(&mut self, window: HWND, page: Page) {
        self.page = page;
        self.hover = 0;
        let boxes = self.boxes();
        for id in YES..=EDIT {
            let on = match id {
                EDIT | CHANGE => page == Page::Install,
                TICKS.. => id - TICKS < boxes.len(),
                _ => !self.labels()[id - YES].is_empty(),
            };
            let (x, y, w, h) = self.scaled(self.area(id));
            let c = self.controls[id];
            if id != EDIT {
                // What a screen reader says.
                let name = match id {
                    CHANGE => "Change folder".into(),
                    TICKS.. if on => format!("{}{}. {}", boxes[id - TICKS].0, if self.ticks[id - TICKS] { ", on" } else { ", off" }, boxes[id - TICKS].1),
                    TICKS.. => String::new(),
                    _ => self.labels()[id - YES].to_string(),
                };
                SetWindowTextW(c, wide(name).as_ptr());
            }
            SetWindowPos(c, null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE | if on { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW });
            EnableWindow(c, on as i32);
        }
        if page != Page::Working {
            SetFocus(self.controls[YES]);
        }
        InvalidateRect(window, null(), 0);
    }

    unsafe fn begin(&mut self, window: HWND) {
        if !self.removing {
            if !self.plan.update {
                let mut text = [0u16; 1024];
                let n = GetWindowTextW(self.controls[EDIT], text.as_mut_ptr(), 1024).max(0) as usize;
                self.plan.dir = work::place_in(Path::new(String::from_utf16_lossy(&text[..n]).trim().trim_matches('"')));
                [self.plan.desktop, self.plan.start, self.plan.list] = self.ticks;
            }
            self.progress = Default::default();
        }
        self.show(window, Page::Working);
        SetTimer(window, 1, 40, None);
        let (plan, progress, result, to) = (self.plan.clone(), self.progress.clone(), self.result.clone(), window as usize);
        let (removing, all) = (self.removing, self.ticks[0]);
        thread::spawn(move || {
            let r = if removing { work::uninstall(&plan.dir, all) } else { work::install(&plan, &progress) };
            *result.lock().unwrap() = Some(r);
            PostMessageW(to as HWND, FINISHED, 0, 0);
        });
    }

    unsafe fn finished(&mut self, window: HWND) {
        KillTimer(window, 1);
        let result = self.result.lock().unwrap().take();
        match result {
            Some(Err(_)) if self.progress.stop.load(SeqCst) => {
                DestroyWindow(window);
            }
            Some(Err(e)) => {
                self.note = e.to_string();
                self.show(window, Page::Failed);
            }
            _ if self.removing => {
                self.note = match work::data(&self.plan.dir) {
                    Some(d) => format!("Your bookmarks, history, passwords and settings are still in {}.", d.display()),
                    None => "Thanks for trying it.".into(),
                };
                self.show(window, Page::Removed);
            }
            _ if self.plan.update => {
                open_rook(&self.plan.dir, self.open_after);
                DestroyWindow(window);
            }
            _ => self.show(window, Page::Done),
        }
    }

    unsafe fn press(&mut self, window: HWND, id: usize) {
        match (self.page, id) {
            (Page::Install, CHANGE) => {
                if let Some(p) = choose_folder(window) {
                    SetWindowTextW(self.controls[EDIT], wide(work::place_in(&p)).as_ptr());
                }
            }
            (Page::Install | Page::Remove, TICKS..) if id < EDIT => {
                self.ticks[id - TICKS] = !self.ticks[id - TICKS];
                let (page, focus) = (self.page, self.controls[id]);
                self.show(window, page);
                SetFocus(focus);
            }
            (Page::Install | Page::Remove | Page::Failed, YES) => self.begin(window),
            (Page::Working, NO) => self.progress.stop.store(true, SeqCst),
            (Page::Done, YES) => {
                open_rook(&self.plan.dir, true);
                DestroyWindow(window);
            }
            (Page::Done, MORE) => shell::choose_default(),
            (_, YES | NO) => {
                DestroyWindow(window);
            }
            _ => {}
        }
    }
}

unsafe fn choose_folder(window: HWND) -> Option<PathBuf> {
    let title = wide("Where should Rook go?");
    let info = BROWSEINFOW { hwndOwner: window, lpszTitle: title.as_ptr(), ulFlags: BIF_NEWDIALOGSTYLE | BIF_RETURNONLYFSDIRS, ..std::mem::zeroed() };
    let id = SHBrowseForFolderW(&info);
    if id.is_null() {
        return None;
    }
    let mut path = [0u16; 1024];
    let ok = SHGetPathFromIDListW(id, path.as_mut_ptr());
    CoTaskMemFree(id as _);
    let n = path.iter().position(|c| *c == 0).unwrap_or(0);
    (ok != 0 && n > 0).then(|| String::from_utf16_lossy(&path[..n]).into())
}

fn open_rook(dir: &Path, wanted: bool) {
    if wanted {
        let _ = Command::new(dir.join("rook.exe")).current_dir(dir).spawn();
    }
}

unsafe extern "system" fn handle(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let page = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut Window;
    let Some(s) = page.as_mut() else { return DefWindowProcW(window, message, w, l) };
    match message {
        WM_PAINT => {
            let mut ps = std::mem::zeroed();
            let to = BeginPaint(window, &mut ps);
            let all = (0, 0, s.px(SIZE.0), s.px(SIZE.1));
            s.through_sheet(to, all, |_| {});
            EndPaint(window, &ps);
        }
        WM_ERASEBKGND => return 1,
        WM_DRAWITEM => {
            s.draw_control(&*(l as *const DRAWITEMSTRUCT));
            return 1;
        }
        WM_CTLCOLOREDIT => {
            SetTextColor(w as HDC, gdi(TEXT));
            SetBkColor(w as HDC, gdi(FIELD));
            return s.field as LRESULT;
        }
        WM_CTLCOLORBTN => return GetStockObject(NULL_BRUSH) as LRESULT,
        WM_SETCURSOR => {
            let now = s.controls.iter().position(|c| *c as usize == w && !c.is_null()).filter(|i| *i != EDIT).unwrap_or(0);
            if now != s.hover {
                for id in [s.hover, now] {
                    if id > 0 {
                        InvalidateRect(s.controls[id], null(), 0);
                    }
                }
                s.hover = now;
            }
            if now > 0 {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                return 1;
            }
            return DefWindowProcW(window, message, w, l);
        }
        WM_COMMAND if w >> 16 == 0 => match w & 0xffff {
            // Enter and Escape arrive as the numbers 1 and 2, like the first two buttons.
            id @ 1..=EDIT => s.press(window, id),
            _ => {}
        },
        WM_TIMER => {
            let (x, y, bw, bh) = s.scaled(BAR);
            InvalidateRect(window, &RECT { left: x, top: y, right: x + bw, bottom: y + bh }, 0);
        }
        FINISHED => s.finished(window),
        WM_CLOSE => {
            if s.page == Page::Working {
                s.progress.stop.store(!s.removing, SeqCst);
            } else {
                DestroyWindow(window);
            }
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(window, message, w, l),
    }
    0
}

fn show(plan: Plan, removing: bool, open_after: bool) {
    // SAFETY: all of this runs on one thread. `s` outlives the window, which is gone when the loop ends.
    // The pictures and letters made here live as long as the program.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let (mut plus, mut start): (usize, GdiplusStartupInput) = (0, std::mem::zeroed());
        start.GdiplusVersion = 1;
        GdiplusStartup(&mut plus, &start, null_mut());
        for f in [&include_bytes!("regular.ttf")[..], &include_bytes!("semibold.ttf")[..]] {
            let mut n = 0;
            AddFontMemResourceEx(f.as_ptr() as _, f.len() as u32, null(), &mut n);
        }
        let (app, dpi) = (GetModuleHandleW(null()), GetDpiForSystem());
        let scale = dpi as f32 / 96.0;
        let font = |size: i32, face: &str| CreateFontW(-(size as f32 * scale) as i32, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, wide(face).as_ptr());
        let icon = LoadImageW(app, std::ptr::without_provenance(1), IMAGE_ICON, (56.0 * scale) as i32, (56.0 * scale) as i32, 0) as HICON;
        let place = plan.dir.clone();
        let updating = plan.update;
        let mut s = Window {
            scale, icon, removing, plan, open_after,
            page: if removing { Page::Remove } else { Page::Install },
            ticks: if removing { [false; 3] } else { work::usual_ticks() },
            controls: [null_mut(); EDIT + 1],
            fonts: [font(30, "Rook Semibold"), font(16, "Rook Regular"), font(14, "Rook Regular"), font(15, "Rook Semibold")],
            field: CreateSolidBrush(gdi(FIELD)),
            hover: 0, note: String::new(),
            progress: Default::default(), result: Default::default(),
        };
        let name = wide("RookSetup");
        let class = WNDCLASSW { lpfnWndProc: Some(handle), hInstance: app, lpszClassName: name.as_ptr(), hIcon: icon, hCursor: LoadCursorW(null_mut(), IDC_ARROW), ..std::mem::zeroed() };
        RegisterClassW(&class);
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let mut r = RECT { left: 0, top: 0, right: s.px(SIZE.0), bottom: s.px(SIZE.1) };
        AdjustWindowRectExForDpi(&mut r, style, 0, 0, dpi);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let (x, y) = ((GetSystemMetrics(SM_CXSCREEN) - w) / 2, (GetSystemMetrics(SM_CYSCREEN) - h) * 2 / 5);
        let title = if removing { "Remove Rook" } else { "Rook Setup" };
        let window = CreateWindowExW(0, name.as_ptr(), wide(title).as_ptr(), style, x, y, w, h, null_mut(), null_mut(), app, null());
        let (dark, edge) = (1i32, gdi(SURFACE));
        DwmSetWindowAttribute(window, 20, &dark as *const i32 as *const _, 4);
        DwmSetWindowAttribute(window, 35, &edge as *const u32 as *const _, 4);
        // In the order of the Tab key.
        for id in [EDIT, CHANGE, TICKS, TICKS + 1, TICKS + 2, YES, NO, MORE] {
            let (class, how) = if id == EDIT { ("EDIT", 0x0080 /* ES_AUTOHSCROLL */) } else { ("BUTTON", BS_OWNERDRAW as u32) };
            s.controls[id] = CreateWindowExW(0, wide(class).as_ptr(), null(), WS_CHILD | WS_TABSTOP | how, 0, 0, 0, 0, window, std::ptr::without_provenance_mut(id), app, null());
        }
        SendMessageW(s.controls[EDIT], WM_SETFONT, s.fonts[1] as usize, 0);
        SetWindowTextW(s.controls[EDIT], wide(&place).as_ptr());
        SetWindowLongPtrW(window, GWLP_USERDATA, &mut s as *mut Window as isize);
        let first = s.page;
        s.show(window, first);
        ShowWindow(window, SW_SHOWNORMAL);
        if updating {
            s.begin(window);
        }
        let mut m = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(window, &m) == 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}

/// The name of the copies below, which are in the folder for temporary files.
const COPY: &str = "RookUninstall-";

/// A program can't delete its own folder, so a copy does the work. That copy can't delete itself either:
/// it stays in the temporary files until Windows cleans those, or until this program runs again.
fn remove_from_outside(dir: &Path, args: &[String]) -> io::Result<()> {
    let copy = std::env::temp_dir().join(format!("{COPY}{}.exe", std::process::id()));
    fs::copy(work::here()?, &copy)?;
    Command::new(&copy).arg("--remove-from").arg(dir).args(args).current_dir(std::env::temp_dir()).spawn()?;
    Ok(())
}

fn tidy() {
    for e in fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(COPY) {
            let _ = fs::remove_file(e.path());
        }
    }
}

fn main() {
    tidy();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |n: &str| args.iter().any(|a| a == n);
    let value = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).map(PathBuf::from);
    let silent = has("--silent");
    let me = work::here().unwrap_or_default();
    let from = value("--remove-from");
    let result = if let Some(dir) = from {
        if silent {
            // The program that started this one is still closing.
            thread::sleep(std::time::Duration::from_millis(600));
            work::uninstall(&dir, has("--delete-data"))
        } else {
            show(Plan { dir, ..Default::default() }, true, false);
            Ok(())
        }
    } else if me.file_stem().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("uninstall")) {
        remove_from_outside(me.parent().unwrap_or(Path::new("")), &args)
    } else {
        let plan = Plan {
            dir: value("--dir").unwrap_or_else(work::usual_place),
            desktop: !has("--no-desktop"), start: !has("--no-start-menu"), list: has("--list-as-browser"), update: has("--update"),
        };
        if silent {
            let r = work::install(&plan, &Progress::default());
            if r.is_ok() {
                open_rook(&plan.dir, has("--open"));
            }
            r
        } else {
            show(plan, false, has("--open"));
            Ok(())
        }
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
