//! The window that asks for your password before the browser starts.
use crate::wide;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE, VK_RETURN};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Answer {
    Opened,
    /// Start without the old sign-ins.
    Forget,
    Quit,
}

/// Colours of the setup pages, as 0xRRGGBB.
const TOP: u32 = 0x1c2246;
const BOTTOM: u32 = 0x151932;
const TEXT: u32 = 0xe3e6f2;
const DIM: u32 = 0x9aa5d2;
const FIELD: u32 = 0x2a3157;
const MAIN: u32 = 0x3450d1;
const WARN: u32 = 0xffb4ab;

/// Left, top, width, height before scaling.
type Area = (i32, i32, i32, i32);
const SIZE: (i32, i32) = (430, 318);
const INPUT: Area = (32, 158, 366, 44);
const YES: Area = (32, 252, 0, 38);

struct Page<'a> {
    scale: f32,
    edit: HWND,
    fonts: [HFONT; 3],
    field: HBRUSH,
    icon: HICON,
    note: &'static str,
    /// Asking whether to go on without the sign-ins.
    sure: bool,
    hover: usize,
    answer: Answer,
    attempt: &'a dyn Fn(&str) -> bool,
}

fn gdi(c: u32) -> COLORREF {
    (c & 0xff) << 16 | (c & 0xff00) | c >> 16
}

impl Page<'_> {
    fn px(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }

    fn buttons(&self) -> [(Area, &'static str); 2] {
        let (x, y, _, h) = YES;
        if self.sure {
            [((x, y, 168, h), "Start without them"), ((x + 176, y, 84, h), "Back")]
        } else {
            [((x, y, 96, h), "Unlock"), ((x + 104, y, 186, h), "I forgot my password")]
        }
    }

    /// 1 or 2 for a button, 0 for none.
    fn at(&self, l: LPARAM) -> usize {
        let (x, y) = ((l & 0xffff) as i16 as i32, (l >> 16 & 0xffff) as i16 as i32);
        let inside = |(a, b, w, h): Area| x >= self.px(a) && x < self.px(a + w) && y >= self.px(b) && y < self.px(b + h);
        self.buttons().iter().position(|(area, _)| inside(*area)).map_or(0, |i| i + 1)
    }

    unsafe fn round(&self, g: *mut GpGraphics, (x, y, w, h): Area, radius: i32, colour: u32) {
        let (x, y, w, h, d) = (self.px(x) as f32, self.px(y) as f32, self.px(w) as f32, self.px(h) as f32, self.px(radius * 2) as f32);
        let (mut path, mut brush) = (null_mut(), null_mut());
        GdipCreatePath(FillModeAlternate, &mut path);
        for (cx, cy, from) in [(x, y, 180.0), (x + w - d, y, 270.0), (x + w - d, y + h - d, 0.0), (x, y + h - d, 90.0)] {
            GdipAddPathArc(path, cx, cy, d, d, from, 90.0);
        }
        GdipClosePathFigure(path);
        GdipCreateSolidFill(0xff00_0000 | colour, &mut brush);
        GdipFillPath(g, brush as *mut GpBrush, path);
        GdipDeleteBrush(brush as *mut GpBrush);
        GdipDeletePath(path);
    }

    unsafe fn write(&self, dc: HDC, text: &str, (x, y, w, h): Area, font: usize, colour: u32, how: DRAW_TEXT_FORMAT) {
        let mut r = RECT { left: self.px(x), top: self.px(y), right: self.px(x + w), bottom: self.px(y + h) };
        let mut t = wide(text);
        SelectObject(dc, self.fonts[font]);
        SetTextColor(dc, gdi(colour));
        DrawTextW(dc, t.as_mut_ptr(), -1, &mut r, how | DT_NOPREFIX);
    }

    unsafe fn paint(&self, window: HWND) {
        let (mut ps, mut r): (PAINTSTRUCT, RECT) = (std::mem::zeroed(), std::mem::zeroed());
        let to = BeginPaint(window, &mut ps);
        GetClientRect(window, &mut r);
        let dc = CreateCompatibleDC(to);
        let sheet = CreateCompatibleBitmap(to, r.right, r.bottom);
        let old = SelectObject(dc, sheet);
        for y in 0..r.bottom {
            let mix = |shift: u32| {
                let (a, b) = ((TOP >> shift & 0xff) as i32, (BOTTOM >> shift & 0xff) as i32);
                (a + (b - a) * y / r.bottom.max(1)) as u32
            };
            SetDCBrushColor(dc, mix(0) << 16 | mix(8) << 8 | mix(16));
            FillRect(dc, &RECT { left: 0, top: y, right: r.right, bottom: y + 1 }, GetStockObject(DC_BRUSH) as HBRUSH);
        }
        let mut g = null_mut();
        GdipCreateFromHDC(dc, &mut g);
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        if !self.sure {
            self.round(g, INPUT, 13, FIELD);
        }
        for (i, (area, _)) in self.buttons().iter().enumerate() {
            let over = self.hover == i + 1;
            self.round(g, *area, 19, match (i, over) { (0, false) => MAIN, (0, true) => 0x3f5ee0, (_, false) => 0x262d52, _ => 0x343c69 });
        }
        GdipDeleteGraphics(g);
        DrawIconEx(dc, self.px(32), self.px(26), self.icon, self.px(44), self.px(44), 0, null_mut(), DI_NORMAL);
        SetBkMode(dc, TRANSPARENT as i32);
        let (title, text) = if self.sure {
            ("Start without your sign-ins?", "Rook can\u{2019}t read them without the password. You\u{2019}ll have to sign in to your sites again, and passwords saved in Rook are lost. Your bookmarks and history stay.")
        } else {
            ("Unlock Rook", "Your sign-ins are locked with your password.")
        };
        self.write(dc, title, (32, 84, 366, 34), 0, TEXT, DT_SINGLELINE);
        self.write(dc, text, (32, 120, 366, 110), 1, DIM, DT_WORDBREAK);
        self.write(dc, self.note, (32, 211, 366, 24), 1, WARN, DT_SINGLELINE);
        for (i, (area, label)) in self.buttons().iter().enumerate() {
            self.write(dc, label, *area, 2, if i == 0 { 0xffffff } else { TEXT }, DT_SINGLELINE | DT_CENTER | DT_VCENTER);
        }
        BitBlt(to, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old);
        DeleteObject(sheet);
        DeleteDC(dc);
        EndPaint(window, &ps);
    }

    unsafe fn finish(&mut self, window: HWND, answer: Answer) {
        self.answer = answer;
        DestroyWindow(window);
    }

    unsafe fn attempt(&mut self, window: HWND) {
        let mut text = [0u16; 512];
        let n = GetWindowTextW(self.edit, text.as_mut_ptr(), text.len() as i32).max(0) as usize;
        if n == 0 {
            return;
        }
        self.note = "";
        if (self.attempt)(&String::from_utf16_lossy(&text[..n])) {
            return self.finish(window, Answer::Opened);
        }
        self.note = "That isn\u{2019}t the password.";
        SendMessageW(self.edit, 0x00B1 /* EM_SETSEL */, 0, -1);
        InvalidateRect(window, null(), 0);
    }

    unsafe fn ask_if_sure(&mut self, window: HWND, sure: bool) {
        self.sure = sure;
        self.note = "";
        ShowWindow(self.edit, if sure { SW_HIDE } else { SW_SHOW });
        SetFocus(if sure { window } else { self.edit });
        InvalidateRect(window, null(), 0);
    }
}

unsafe extern "system" fn handle(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let page = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut Page;
    let Some(page) = page.as_mut() else { return DefWindowProcW(window, message, w, l) };
    match message {
        WM_PAINT => page.paint(window),
        WM_ERASEBKGND => return 1,
        WM_CTLCOLOREDIT => {
            SetTextColor(w as HDC, gdi(TEXT));
            SetBkColor(w as HDC, gdi(FIELD));
            return page.field as LRESULT;
        }
        WM_MOUSEMOVE => {
            let now = page.at(l);
            if now != page.hover {
                page.hover = now;
                InvalidateRect(window, null(), 0);
            }
            SetCursor(LoadCursorW(null_mut(), if now > 0 { IDC_HAND } else { IDC_ARROW }));
        }
        WM_SETCURSOR if l & 0xffff == HTCLIENT as isize && w == window as usize => return 1,
        WM_LBUTTONUP => match (page.at(l), page.sure) {
            (1, false) => page.attempt(window),
            (2, false) => page.ask_if_sure(window, true),
            (1, true) => page.finish(window, Answer::Forget),
            (2, true) => page.ask_if_sure(window, false),
            _ => {}
        },
        WM_ACTIVATE if w & 0xffff != 0 && !page.sure => {
            SetFocus(page.edit);
        }
        WM_CLOSE => page.finish(window, Answer::Quit),
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(window, message, w, l),
    }
    0
}

/// Shows the window until the password is right, the sign-ins are given up, or it is closed.
pub fn ask(attempt: &dyn Fn(&str) -> bool) -> Answer {
    // SAFETY: all of this runs on one thread. `page` outlives the window, which is gone when the loop ends,
    // and everything created here is released below.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let (mut plus, mut start): (usize, GdiplusStartupInput) = (0, std::mem::zeroed());
        start.GdiplusVersion = 1;
        GdiplusStartup(&mut plus, &start, null_mut());
        let (app, dpi) = (GetModuleHandleW(null()), GetDpiForSystem());
        let scale = dpi as f32 / 96.0;
        let face = wide("Segoe UI");
        let font = |size: i32, weight: u32| CreateFontW(-(size as f32 * scale) as i32, 0, 0, 0, weight as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, face.as_ptr());
        let icon = LoadImageW(app, std::ptr::without_provenance(1), IMAGE_ICON, (44.0 * scale) as i32, (44.0 * scale) as i32, 0) as HICON;
        let mut page = Page {
            scale, icon, attempt,
            edit: null_mut(),
            fonts: [font(23, 600), font(14, 400), font(14, 600)],
            field: CreateSolidBrush(gdi(FIELD)),
            note: "", sure: false, hover: 0, answer: Answer::Quit,
        };
        let name = wide("RookUnlock");
        let class = WNDCLASSW { lpfnWndProc: Some(handle), hInstance: app, lpszClassName: name.as_ptr(), hIcon: icon, ..std::mem::zeroed() };
        RegisterClassW(&class);
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut r = RECT { left: 0, top: 0, right: page.px(SIZE.0), bottom: page.px(SIZE.1) };
        AdjustWindowRectExForDpi(&mut r, style, 0, 0, dpi);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let (x, y) = ((GetSystemMetrics(SM_CXSCREEN) - w) / 2, (GetSystemMetrics(SM_CYSCREEN) - h) * 2 / 5);
        let window = CreateWindowExW(0, name.as_ptr(), wide("Rook").as_ptr(), style, x, y, w, h, null_mut(), null_mut(), app, null());
        let dark = 1i32;
        DwmSetWindowAttribute(window, 20, &dark as *const i32 as *const _, 4);
        let (ex, ey, ew, eh) = INPUT;
        page.edit = CreateWindowExW(0, wide("EDIT").as_ptr(), null(), WS_CHILD | WS_VISIBLE | 0x0020 | 0x0080 /* ES_PASSWORD | ES_AUTOHSCROLL */,
            page.px(ex + 16), page.px(ey + (eh - 20) / 2), page.px(ew - 32), page.px(20), window, null_mut(), app, null());
        SendMessageW(page.edit, WM_SETFONT, page.fonts[1] as usize, 0);
        SendMessageW(page.edit, 0x00CC /* EM_SETPASSWORDCHAR */, 0x2022, 0);
        SetWindowLongPtrW(window, GWLP_USERDATA, &mut page as *mut Page as isize);
        ShowWindow(window, SW_SHOW);
        SetForegroundWindow(window);
        SetFocus(page.edit);

        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if m.message == WM_KEYDOWN && m.wParam == VK_RETURN as usize {
                if !page.sure {
                    page.attempt(window);
                }
                continue;
            }
            if m.message == WM_KEYDOWN && m.wParam == VK_ESCAPE as usize {
                if page.sure { page.ask_if_sure(window, false) } else { page.finish(window, Answer::Quit) }
                continue;
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        for f in page.fonts {
            DeleteObject(f);
        }
        DeleteObject(page.field);
        DestroyIcon(page.icon);
        GdiplusShutdown(plus);
        page.answer
    }
}
