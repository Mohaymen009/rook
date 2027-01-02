//! Puts Rook's name and logo into the engine, and switches its password manager back on.
//! Everything is found by what it looks like, never by a fixed position, so this keeps working when the
//! engine is updated. Anything that no longer fits is reported and left as it was.
use crate::{fail, pak};
use std::ffi::c_void;
use std::path::Path;
use std::ptr::null_mut;
use std::{fs, io};
use windows_sys::Win32::Graphics::GdiPlus as gdi;

macro_rules! icons {
    ($name:literal) => {
        [
            (16, include_bytes!(concat!("../brand/", $name, "-16.png")) as &[u8]),
            (24, include_bytes!(concat!("../brand/", $name, "-24.png"))),
            (32, include_bytes!(concat!("../brand/", $name, "-32.png"))),
            (48, include_bytes!(concat!("../brand/", $name, "-48.png"))),
            (64, include_bytes!(concat!("../brand/", $name, "-64.png"))),
            (128, include_bytes!(concat!("../brand/", $name, "-128.png"))),
            (256, include_bytes!(concat!("../brand/", $name, "-256.png"))),
        ]
    };
}
const APP: [(u32, &[u8]); 7] = icons!("app");
const PAGE: [(u32, &[u8]); 7] = icons!("page");
const PRIVATE: &[u8] = include_bytes!("../brand/private-256.png");
const MONO: [(u32, &[u8]); 2] = [(16, include_bytes!("../brand/mono-16.png")), (32, include_bytes!("../brand/mono-32.png"))];

/// The logo with the name next to it: (height, for light pages, for dark pages).
const NAME: [(u32, &[u8], &[u8]); 2] = [
    (32, include_bytes!("../brand/name-dark-32.png"), include_bytes!("../brand/name-light-32.png")),
    (64, include_bytes!("../brand/name-dark-64.png"), include_bytes!("../brand/name-light-64.png")),
];

/// The outline of the logo on a 56 x 56 sheet, the same as in brand/make.py.
const MARK: [(f32, f32); 20] = [
    (9.5, 8.0), (17.5, 8.0), (17.5, 14.5), (24.0, 14.5), (24.0, 8.0), (32.0, 8.0), (32.0, 14.5), (38.5, 14.5), (38.5, 8.0), (46.5, 8.0),
    (46.5, 22.5), (38.0, 29.0), (39.5, 38.5), (46.5, 42.5), (46.5, 48.5), (9.5, 48.5), (9.5, 42.5), (16.5, 38.5), (18.0, 29.0), (9.5, 22.5),
];

/// The engine's servers. Rook does their work on this PC, so these must lead nowhere. Each
/// replacement is as long as the original, because programs store the length separately.
const FIXED: [(&str, &str); 7] = [
    ("services.helium.imput.net", "services-disabled.invalid"),
    ("components.helium.computer", "components-disable.invalid"),
    ("updates.helium.computer", "updates-disable.invalid"),
    ("push.helium.computer", "push-disable.invalid"),
    ("heliumconnectivitycheck.com", "connectivitydisable.invalid"),
    ("crash.helium.computer", "crash-disable.invalid"),
    ("helium_screenshot", "rook_page_capture"),
];
/// Names of experimental options, which the engine shows on its page for them.
/// "noise" on its own is left alone: it is also the name of a setting, and the engine ends itself when its
/// settings page asks for a name it doesn't know.
const OPTIONS: [&str; 6] = ["noise-", "split-clienthello", "update-channel", "hide-page-actions", "native-frame-materials", "containers"];

/// Parts Rook has no use for: the engine's own updater, helpers that need administrator rights, and two that only
/// work after the engine's own installer has told Windows about them.
pub const UNUSED: [&str; 6] = ["helium_update_helper.exe", "elevation_service.exe", "elevated_tracing_service.exe", "notification_helper.exe", "chrome_pwa_launcher.exe", "debug.log"];
/// The makers' proof that the two main files are theirs. It no longer fits once Rook has changed them.
const PROOF: [&str; 2] = ["chrome.exe.sig", "chrome.dll.sig"];

pub struct Report {
    pub passwords: bool,
    pub missing: Vec<&'static str>,
}

pub fn engine(dir: &Path) -> io::Result<Report> {
    let mut report = Report { passwords: false, missing: Vec::new() };
    for name in UNUSED.iter().chain(&PROOF) {
        let _ = fs::remove_file(dir.join(name));
    }
    for e in fs::read_dir(dir)?.flatten() {
        let (path, name) = (e.path(), e.file_name().to_string_lossy().to_lowercase());
        if !(name.ends_with(".exe") || name.ends_with(".dll")) {
            continue;
        }
        let data = fs::read(&path)?;
        if !contains(&data, &utf16("The Helium Authors")) {
            continue;
        }
        let mut p = Program::new(data)?;
        p.strip_signature();
        p.rename();
        if (name == "chrome.dll" || name == "chrome.exe") && !p.icons() {
            report.missing.push("program icons");
        }
        if name == "chrome.dll" {
            p.texts();
            if !p.logo() {
                report.missing.push("logo in menus");
            }
            report.passwords = p.allow_passwords();
            if !report.passwords {
                report.missing.push("password manager");
            }
            if !p.ask_to_save() {
                report.missing.push("question to save a password");
            }
            if !p.addresses() {
                report.missing.push("names of built-in pages");
            }
        }
        fs::write(path, p.b)?;
    }
    let pictures = Pictures::start();
    for name in ["chrome_100_percent.pak", "chrome_200_percent.pak"] {
        let mut p = pak::Pak::parse(&fs::read(dir.join(name))?)?;
        if logos(&mut p, &pictures) == 0 {
            report.missing.push("logo pictures");
        }
        fs::write(dir.join(name), p.to_bytes())?;
    }
    Ok(report)
}

/// The same for the pack with the built-in pages, which the caller has open.
pub fn pages(p: &mut pak::Pak) -> io::Result<()> {
    logos(p, &Pictures::start());
    let mut autofill = false;
    for data in p.items.values_mut().filter(|d| !d.starts_with(PNG)) {
        if empty_drawing(data) {
            *data = [DRAWING, &pak::repack(banner().as_bytes(), &[0x1f, 0x8b])?].concat();
            continue;
        }
        let Ok(text) = String::from_utf8(pak::unpack(data)?) else { continue };
        if !text.contains("elium") && !text.contains(STAR) {
            continue;
        }
        let mut new = page_text(&text);
        if new.contains("<settings-people-page-index") {
            if let Some(with) = autofill_pages(&new) {
                (new, autofill) = (with, true);
            }
        }
        if new != text {
            *data = pak::repack(new.as_bytes(), data)?;
        }
    }
    if !autofill {
        eprintln!("The pages for saved addresses and cards don't fit this engine.");
    }
    Ok(())
}

const DRAWING: &[u8] = b"LOTTIE";

/// The engine comes without the drawing above its "Save password?" question. In its place is an empty one of
/// one by one, which the window stretches into a big blank square.
fn empty_drawing(data: &[u8]) -> bool {
    // After the name: two bytes for the kind of packing, then the unpacked size.
    data.strip_prefix(DRAWING).is_some_and(|d| d.len() > 8 && d[..2] == [0x1e, 0x9b] && d[3..8] == [0; 5] && d[2] < 100)
}

/// Rook's own drawing for that place: its icon. The window makes it 320 wide, whatever its own size is.
fn banner() -> String {
    let fill = |r: f32, g: f32, b: f32| format!(r#"{{"ty":"fl","c":{{"a":0,"k":[{r},{g},{b},1]}},"o":{{"a":0,"k":100}},"r":1}}"#);
    let group = |shape: &str, fill: String| {
        format!(r#"{{"ty":"gr","it":[{shape},{fill},{{"ty":"tr","p":{{"a":0,"k":[0,0]}},"a":{{"a":0,"k":[0,0]}},"s":{{"a":0,"k":[100,100]}},"r":{{"a":0,"k":0}},"o":{{"a":0,"k":100}}}}]}}"#)
    };
    let points: Vec<String> = fit(160.0, 48.0, 32.0).iter().map(|(x, y)| format!("[{x:.2},{y:.2}]")).collect();
    let straight = vec!["[0,0]"; points.len()].join(",");
    let tower = format!(r#"{{"ty":"sh","ks":{{"a":0,"k":{{"c":true,"v":[{}],"i":[{straight}],"o":[{straight}]}}}}}}"#, points.join(","));
    let tile = r#"{"ty":"rc","d":1,"p":{"a":0,"k":[160,48]},"s":{"a":0,"k":[56,56]},"r":{"a":0,"k":14}}"#;
    // What is listed first lies on top.
    format!(
        r#"{{"v":"5.7.0","fr":30,"ip":0,"op":1,"w":320,"h":80,"layers":[{{"ty":4,"ind":1,"ip":0,"op":1,"st":0,"ks":{{}},"shapes":[{},{}]}}]}}"#,
        group(&tower, fill(1.0, 1.0, 1.0)),
        group(tile, fill(0.204, 0.314, 0.82))
    )
}

/// The engine has the pages for saved addresses and cards, but nothing leads to them. This puts them
/// back into its settings. Returns nothing if the settings page looks different from what this expects.
fn autofill_pages(text: &str) -> Option<String> {
    const TITLE: &str = "Autofill and passwords";
    if text.contains("r.AUTOFILL=") {
        return Some(text.to_string());
    }
    let route = "if(visibility.privacy!==false){r.PRIVACY=";
    let view = "  ${this.showPage_(this.pageVisibility_?.privacy)?html`\n    <div slot=\"view\" id=\"privacy\">";
    let menu = "    <a role=\"menuitem\" id=\"privacy\" href=\"/privacy\"";
    if [route, view, menu].iter().any(|w| text.matches(w).count() != 1) {
        return None;
    }
    let children = [("PAYMENTS", "payments"), ("CONTACT_INFO", "contactInfo"), ("IDENTITY_DOCS", "identityDocs"), ("TRAVEL", "travel"), ("PASSKEYS", "passkeys")];
    let children: String = children.iter().map(|(name, path)| format!("r.{name}=r.AUTOFILL.createChild(\"/{path}\");")).collect();
    let text = text
        .replace(route, &format!("r.AUTOFILL=r.BASIC.createSection(\"/autofill\",\"autofill\",\"{TITLE}\");{children}{route}"))
        .replace(view, &format!("  <div slot=\"view\" id=\"autofill\">\n    ${{this.renderPlugin_(this.routes_.AUTOFILL)?html`\n      <settings-autofill-page-index ?in-search-mode=\"${{this.inSearchMode_}}\">\n      </settings-autofill-page-index>\n    `:\"\"}}\n  </div>\n\n{view}"))
        .replace(menu, &format!("    <a role=\"menuitem\" id=\"autofill\" href=\"/autofill\" class=\"cr-nav-menu-item\">\n      <cr-icon icon=\"cr20:password-manager\"></cr-icon>\n      <span class=\"menu-label\">{TITLE}</span>\n      <cr-ripple></cr-ripple>\n    </a>\n{menu}"));
    Some(text)
}

/// How the engine's logo starts in its pages.
const STAR: &str = "M33.3232 52.0297L28 56";
const SOURCE: &str = env!("CARGO_PKG_REPOSITORY");
const PNG: &[u8] = b"\x89PNG";

fn page_text(text: &str) -> String {
    let mut t = text.to_string();
    while let Some(at) = t.find(STAR) {
        let end = t[at..].find('"').map_or(t.len(), |n| at + n);
        let path: Vec<String> = fit(28.0, 28.0, 52.0).iter().map(|(x, y)| format!("{x:.1} {y:.1}")).collect();
        t.replace_range(at..end, &format!("M{}Z", path.join("L")));
    }
    let t = t
        .replace("helium://", "chrome://")
        .replace("https://github.com/imputnet/helium/issues/new", &format!("{SOURCE}/issues/new"))
        .replace("https://helium.computer/privacy", &format!("{SOURCE}/blob/main/PRIVACY.md"))
        .replace("Helium fork:", "Changed version:");
    words(&t)
}

/// Changes the name where it stands alone. Inside longer code names it stays, and so does the credit.
pub fn words(text: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    let letter = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    while let Some(at) = rest.find("Helium") {
        let after = &rest[at + 6..];
        // $1 and the like stand for something else, so a name right after one stands alone.
        let before = rest[..at].strip_suffix(|c: char| c.is_ascii_digit()).filter(|b| b.ends_with('$')).map_or(rest[..at].chars().next_back(), |_| None);
        let whole = !letter(before) && !letter(after.chars().next()) && !after.starts_with(" Authors");
        out.push_str(&rest[..at]);
        out.push_str(if whole { "Rook" } else { "Helium" });
        rest = after;
    }
    out.push_str(rest);
    out
}

/// The logo's outline around a middle point, `size` high.
fn fit(x: f32, y: f32, size: f32) -> Vec<(f32, f32)> {
    let k = size / 40.5;
    MARK.iter().map(|(a, b)| (x + (a - 28.0) * k, y + (b - 28.25) * k)).collect()
}

fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn find(b: &[u8], what: &[u8], from: usize) -> Option<usize> {
    let last = b.len().checked_sub(what.len())?;
    let mut at = from;
    while at <= last {
        at += b[at..=last].iter().position(|c| *c == what[0])?;
        if b[at..].starts_with(what) {
            return Some(at);
        }
        at += 1;
    }
    None
}
fn contains(b: &[u8], what: &[u8]) -> bool {
    find(b, what, 0).is_some()
}

struct Section {
    name: [u8; 8],
    address: usize,
    at: usize,
    size: usize,
}

/// A Windows program file.
struct Program {
    b: Vec<u8>,
    sections: Vec<Section>,
    header: usize,
}

impl Program {
    fn new(b: Vec<u8>) -> io::Result<Program> {
        let mut p = Program { b, sections: Vec::new(), header: 0 };
        let bad = || fail("the engine's program files have an unknown format");
        let start = p.u32(0x3c);
        if p.b.get(start..start + 4) != Some(b"PE\0\0") || p.u16(start + 24) != 0x20b {
            return Err(bad());
        }
        p.header = start + 24;
        let (count, size) = (p.u16(start + 6), p.u16(start + 20));
        for i in 0..count {
            let q = p.header + size + i * 40;
            let name = p.b.get(q..q + 8).ok_or_else(bad)?.try_into().unwrap();
            p.sections.push(Section { name, address: p.u32(q + 12), at: p.u32(q + 20), size: p.u32(q + 16) });
        }
        Ok(p)
    }

    fn u16(&self, at: usize) -> usize {
        self.b.get(at..at + 2).map_or(0, |s| u16::from_le_bytes([s[0], s[1]]) as usize)
    }
    fn u32(&self, at: usize) -> usize {
        self.b.get(at..at + 4).map_or(0, |s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
    }
    fn put(&mut self, at: usize, v: &[u8]) {
        self.b[at..at + v.len()].copy_from_slice(v);
    }

    fn section(&self, name: &str) -> Option<&Section> {
        self.sections.iter().find(|s| s.name.starts_with(name.as_bytes()) && s.name[name.len()..].iter().all(|c| *c == 0))
    }
    fn range(&self, name: &str) -> std::ops::Range<usize> {
        self.section(name).map_or(0..0, |s| s.at..(s.at + s.size).min(self.b.len()))
    }
    fn offset(&self, address: usize) -> Option<usize> {
        self.sections.iter().find(|s| (s.address..s.address + s.size).contains(&address)).map(|s| address - s.address + s.at)
    }
    fn address(&self, offset: usize) -> Option<usize> {
        self.sections.iter().find(|s| (s.at..s.at + s.size).contains(&offset)).map(|s| offset - s.at + s.address)
    }

    /// The makers' signature no longer fits once the file is changed, and a wrong one looks worse than none.
    fn strip_signature(&mut self) {
        let entry = self.header + 112 + 4 * 8;
        let (at, size) = (self.u32(entry), self.u32(entry + 4));
        if at > 0 && at + size >= self.b.len() {
            self.b.truncate(at);
        }
        self.put(entry, &[0; 8]);
        self.put(self.header + 64, &[0; 4]);
    }

    fn swap(&mut self, old: &[u8], new: &[u8]) {
        assert_eq!(old.len(), new.len());
        let mut from = 0;
        while let Some(at) = find(&self.b, old, from) {
            self.put(at, new);
            from = at + old.len();
        }
    }

    /// The name in Windows' own format: what Task Manager and a file's properties show.
    fn rename(&mut self) {
        for (old, new) in FIXED {
            self.swap(old.as_bytes(), new.as_bytes());
            self.swap(&utf16(old), &utf16(new));
        }
        self.swap(&utf16("helium://"), &utf16("chrome://"));
        for area in [self.range(".rdata"), self.range(".rsrc")] {
            for (old, new) in [("The Helium Authors", "Rook contributors"), ("Helium", "Rook"), ("imput", "Rook")] {
                let (what, mut from) = (utf16(old), area.start);
                while let Some(at) = find(&self.b[..area.end], &what, from) {
                    from = at + what.len();
                    let end = (at..area.end).step_by(2).find(|i| self.u16(*i) == 0).unwrap_or(from);
                    let before = &self.b[at.saturating_sub(40)..at];
                    // "Copyright ... The Helium Authors" has to stay. Their licence asks for it.
                    if contains(before, &utf16("Copyright")) || self.b[at..end].starts_with(&utf16("Helium Authors")) || end - at > 400 {
                        continue;
                    }
                    let mut text = utf16(new);
                    text.extend_from_slice(&self.b[from..end]);
                    text.resize(end - at, 0);
                    self.put(at, &text);
                }
            }
        }
    }

    /// Sentences inside the program, such as the explanations of experimental options.
    fn texts(&mut self) {
        for o in OPTIONS {
            self.swap(format!("\0helium-{o}").as_bytes(), format!("\0engine-{o}").as_bytes());
        }
        let area = self.range(".rdata");
        let mut from = area.start;
        let plain = |c: u8| (32..127).contains(&c) || c == b'\n' || c >= 0x80;
        while let Some(at) = find(&self.b[..area.end], b"Helium", from) {
            let start = (area.start..at).rev().find(|i| !plain(self.b[*i])).map_or(area.start, |i| i + 1);
            let end = (at..area.end).find(|i| !plain(self.b[*i])).unwrap_or(area.end);
            from = end;
            let Ok(text) = std::str::from_utf8(&self.b[start..end]) else { continue };
            // Code names have no spaces. A sentence keeps its length with spaces at the end.
            if text.contains(' ') && !text.contains("::") && !text.contains('\\') && !text.contains('{') {
                let mut new = words(text).into_bytes();
                new.resize(end - start, b' ');
                self.put(start, &new);
            }
        }
    }

    /// The engine refuses to save passwords, whatever you choose. One small function does nothing but
    /// switch off both settings for it. This makes that function return before it does.
    fn allow_passwords(&mut self) -> bool {
        let text = self.range(".text");
        let Some(base) = self.section(".text").map(|s| s.address) else { return false };
        let place = |p: &Program, name: &str| find(&p.b, format!("\0{name}\0").as_bytes(), 0).and_then(|at| p.address(at + 1));
        let (Some(save), Some(keys)) = (place(self, "credentials_enable_service"), place(self, "credentials_enable_passkeys")) else { return false };
        // `lea register, [address]` is 48 or 4C, 8D, a byte ending in 101, then the distance.
        let points_to = |p: &Program, i: usize, target: usize| {
            p.b[i] & 0xfb == 0x48 && p.b[i + 1] == 0x8d && p.b[i + 2] & 0xc7 == 5 && {
                let next = (i + 7 - text.start + base) as i64;
                next + p.u32(i + 3) as u32 as i32 as i64 == target as i64
            }
        };
        let table = self.header + 112 + 3 * 8;
        let (Some(list), size) = (self.offset(self.u32(table)), self.u32(table + 4)) else { return false };
        let mut found = Vec::new();
        for i in text.start..text.end.saturating_sub(7) {
            if !points_to(self, i, keys) {
                continue;
            }
            let here = i - text.start + base;
            let inside = (0..size / 12).map(|n| (self.u32(list + n * 12), self.u32(list + n * 12 + 4))).find(|(a, b)| (*a..*b).contains(&here));
            let Some((start, end)) = inside.filter(|(a, b)| b - a < 300) else { continue };
            let Some(first) = self.offset(start) else { continue };
            if (first..first + end - start - 7).any(|j| points_to(self, j, save)) {
                found.push(first);
            }
        }
        found.dedup();
        if let [only] = found[..] {
            self.b[only] = 0xc3;
        }
        found.len() == 1
    }

    /// The engine no longer has the key symbol in the address bar, and gives up on asking whether to save
    /// a password when that symbol is missing. The code after that check copes without the symbol, so this
    /// makes the jump to it unconditional.
    fn ask_to_save(&mut self) -> bool {
        const CALL: usize = 5;
        // What follows the call that fetches the symbol: three arguments, the saved registers, and a jump.
        let end = [0x48, 0x89, 0xf1, 0x48, 0x89, 0xda, 0x49, 0x89, 0xc0, 0x48, 0x83, 0xc4, 0x28, 0x5b, 0x5f, 0x5e, 0x41, 0x5e, 0xe9];
        let text = self.range(".text");
        let (mut from, mut found) = (text.start + 200, Vec::new());
        while let Some(at) = self.b.get(..text.end).and_then(|b| find(b, &end, from)) {
            from = at + end.len();
            let number = at - CALL - 5;
            if self.b[number] != 0xba || self.b[number + 3..number + 6] != [0, 0, 0xe8] {
                continue;
            }
            // `test rax, rax` and a short jump, right after a call.
            let check = (number - 110..number - 50).find(|i| {
                self.b[*i..].starts_with(&[0x48, 0x85, 0xc0, 0x75]) && self.b[*i - CALL] == 0xe8 && self.b[*i - CALL - 3..].starts_with(&[0x48, 0x89, 0xc1])
            });
            found.extend(check.map(|i| i + 3));
        }
        if let [only] = found[..] {
            self.b[only] = 0xeb;
        }
        found.len() == 1
    }

    /// The engine shows its own pages in the address bar under its own name. This gives them back the name
    /// that Chromium uses, which is just as long.
    fn addresses(&mut self) -> bool {
        ["", "://"].iter().all(|end| {
            let (old, new) = (utf16(&format!("\0helium{end}\0")), utf16(&format!("\0chrome{end}\0")));
            let mut from = 0;
            while let Some(at) = find(&self.b, &old, from) {
                self.b[at..at + new.len()].copy_from_slice(&new);
                from = at + new.len();
            }
            contains(&self.b, &new)
        })
    }

    /// The logo drawn in the menu and the address bar, stored as a list of points.
    fn logo(&mut self) -> bool {
        let mut done = false;
        for (x, y) in [(33.19f32, 51.17f32), (145.97, 207.81)] {
            let first = [x.to_le_bytes(), y.to_le_bytes()].concat();
            let mut from = 0;
            while let Some(at) = find(&self.b, &first, from) {
                from = at + 8;
                let line = self.u32(at + 8);
                // 24 lines follow, each with the same command in front.
                if (0..24).any(|i| self.u32(at + 8 + i * 12) != line) {
                    continue;
                }
                let number = |p: &Program, q: usize| f32::from_bits(p.u32(q) as u32);
                let heights: Vec<f32> = (0..25).map(|i| number(self, at + i * 12 + 4)).collect();
                let (low, high) = heights.iter().fold((f32::MAX, f32::MIN), |(l, h), y| (l.min(*y), h.max(*y)));
                let middle = (low + high) / 2.0;
                let mut new = fit(middle, middle, (high - low) * if x < 50.0 { 0.9 } else { 0.78 });
                new.resize(25, new[0]);
                for (i, (a, b)) in new.iter().enumerate() {
                    self.put(at + i * 12, &[a.to_le_bytes(), b.to_le_bytes()].concat());
                }
                done = true;
            }
        }
        done
    }

    /// Replaces the icons Windows shows. New ones go where the old ones are, so they can't be larger.
    fn icons(&mut self) -> bool {
        let Some(root) = self.section(".rsrc").map(|s| s.at) else { return false };
        let mut all = Vec::new();
        self.walk(root, 0, &mut Vec::new(), &mut all);
        let mut done = false;
        for (path, entry) in all.iter().filter(|(p, _)| p[0] == 14) {
            let set: &[(u32, &[u8])] = match self.resource_name(root, path[1]).as_str() {
                "101" | "IDR_MAINFRAME" => &APP,
                "IDR_X006_HTML_DOC" | "IDR_X007_PDF_DOC" => &PAGE,
                "IDR_X003_INCOGNITO" => &[(256, PRIVATE)],
                _ => continue,
            };
            let Some(list) = self.offset(self.u32(*entry)) else { continue };
            for i in 0..self.u16(list + 4) {
                let line = list + 6 + i * 14;
                let size = match self.b[line] {
                    0 => 256,
                    n => n as u32,
                };
                let Some((_, picture)) = set.iter().find(|(n, _)| *n == size) else { continue };
                let id = self.u16(line + 12);
                let Some((_, icon)) = all.iter().find(|(p, _)| p[0] == 3 && p[1] == id) else { continue };
                let Some(at) = self.offset(self.u32(*icon)) else { continue };
                if picture.len() <= self.u32(icon + 4) {
                    self.put(at, picture);
                    self.put(icon + 4, &(picture.len() as u32).to_le_bytes());
                    self.put(line + 8, &(picture.len() as u32).to_le_bytes());
                    done = true;
                }
            }
        }
        done
    }

    fn resource_name(&self, root: usize, id: usize) -> String {
        if id >> 31 == 0 {
            return id.to_string();
        }
        let at = root + (id & 0x7fff_ffff);
        String::from_utf16_lossy(&(0..self.u16(at)).map(|i| self.u16(at + 2 + i * 2) as u16).collect::<Vec<_>>())
    }

    /// Lists the resources as ([type, name, language], where its entry is).
    fn walk(&self, root: usize, at: usize, path: &mut Vec<usize>, all: &mut Vec<(Vec<usize>, usize)>) {
        for i in 0..self.u16(root + at + 12) + self.u16(root + at + 14) {
            let line = root + at + 16 + i * 8;
            path.push(self.u32(line));
            let to = self.u32(line + 4);
            if to >> 31 == 0 {
                all.push((path.clone(), root + to));
            } else if path.len() < 3 {
                self.walk(root, to & 0x7fff_ffff, path, all);
            }
            path.pop();
        }
    }
}

/// Windows' picture reader.
struct Pictures(usize);

#[link(name = "shlwapi")]
extern "system" {
    fn SHCreateMemStream(data: *const u8, size: u32) -> *mut c_void;
}

impl Pictures {
    fn start() -> Pictures {
        let mut token = 0;
        // SAFETY: an all-zero start structure with the version set is what GDI+ asks for.
        unsafe {
            let mut input: gdi::GdiplusStartupInput = std::mem::zeroed();
            input.GdiplusVersion = 1;
            gdi::GdiplusStartup(&mut token, &input, null_mut());
        }
        Pictures(token)
    }

    /// The size of a picture and its colours at these places, given as parts of the width and height.
    fn colours(&self, png: &[u8], places: &[(f32, f32)]) -> Option<(u32, u32, Vec<u32>)> {
        type Method = unsafe extern "system" fn(*mut c_void) -> u32;
        // SAFETY: the stream copies `png`. The picture is released before the stream, whose third method is Release.
        unsafe {
            let stream = SHCreateMemStream(png.as_ptr(), png.len() as u32);
            if stream.is_null() {
                return None;
            }
            let (mut picture, mut w, mut h) = (null_mut(), 0, 0);
            let mut result = None;
            if gdi::GdipCreateBitmapFromStream(stream as _, &mut picture) == 0 {
                gdi::GdipGetImageWidth(picture as _, &mut w);
                gdi::GdipGetImageHeight(picture as _, &mut h);
                let all = places.iter().map(|(x, y)| {
                    let mut c = 0;
                    gdi::GdipBitmapGetPixel(picture, (*x * w as f32) as i32, (*y * h as f32) as i32, &mut c);
                    c
                });
                result = Some((w, h, all.collect()));
                gdi::GdipDisposeImage(picture as _);
            }
            let methods = *(stream as *const *const [Method; 3]);
            (*methods)[2](stream);
            result
        }
    }
}

impl Drop for Pictures {
    fn drop(&mut self) {
        // SAFETY: nothing made with GDI+ is left.
        unsafe { gdi::GdiplusShutdown(self.0) };
    }
}

fn near(c: u32, want: u32, by: i32) -> bool {
    c >> 24 > 200 && [0, 8, 16].iter().all(|s| ((c >> s & 255) as i32 - (want >> s & 255) as i32).abs() <= by)
}

/// Replaces every picture of the engine's logo: a white star on a blue tile, or a plain grey star.
fn logos(p: &mut pak::Pak, pictures: &Pictures) -> usize {
    let places = [(0.5, 0.1), (0.1, 0.5), (0.9, 0.5), (0.5, 0.5), (0.3, 0.5), (0.5, 0.25), (0.02, 0.02)];
    let mut done = 0;
    for data in p.items.values_mut().filter(|d| d.starts_with(PNG)) {
        let Some((size, height, c)) = pictures.colours(data, &places) else { continue };
        if size * 8 == height * 35 {
            if let Some((_, dark, light)) = NAME.iter().find(|n| n.0 == height) {
                *data = if near(c[1], 0xffffff, 40) { light } else { dark }.to_vec();
                done += 1;
            }
        }
        if size != height {
            continue;
        }
        let tile = c[..3].iter().filter(|c| near(**c, 0x3450d1, 26)).count() >= 2 && near(c[3], 0xffffff, 40);
        let star = size <= 32 && near(c[3], 0x5f6368, 60) && near(c[5], 0x5f6368, 60) && c[4] >> 24 < 90 && c[1] >> 24 < 60 && c[6] >> 24 == 0;
        let new = match (tile, star) {
            (true, _) => APP.iter().find(|(n, _)| *n == size),
            (_, true) => MONO.iter().find(|(n, _)| *n == size),
            _ => None,
        };
        if let Some((_, picture)) = new {
            *data = picture.to_vec();
            done += 1;
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_change_only_where_they_stand_alone() {
        assert_eq!(words("About &Helium"), "About &Rook");
        assert_eq!(words("class HeliumServices { name = 'Helium' }"), "class HeliumServices { name = 'Rook' }");
        assert_eq!(words("Copyright The Helium Authors. Helium"), "Copyright The Helium Authors. Rook");
        assert!(page_text("go to helium://settings").contains("chrome://settings"));
        let logo = page_text("<path d=\"M33.3232 52.0297L28 56L1 2Z\"/>");
        assert!(!logo.contains(STAR) && logo.starts_with("<path d=\"M") && logo.ends_with("Z\"/>"));
    }

    #[test]
    fn only_the_empty_drawing_is_replaced() {
        let drawing = |size: u8, more: u8| [DRAWING, &[0x1e, 0x9b, size, more, 0, 0, 0, 0, 1, 2]].concat();
        assert!(empty_drawing(&drawing(60, 0)));
        assert!(!empty_drawing(&drawing(60, 1)) && !empty_drawing(&drawing(200, 0)) && !empty_drawing(b"LOTTIE") && !empty_drawing(b""));
        let b = banner();
        assert_eq!((b.matches('{').count(), b.matches('[').count()), (b.matches('}').count(), b.matches(']').count()));
    }

    #[test]
    fn replacements_keep_their_length() {
        assert!(FIXED.iter().all(|(a, b)| a.len() == b.len()));
    }

    #[test]
    fn finds_bytes() {
        assert_eq!(find(b"xxabcabd", b"abd", 0), Some(5));
        assert_eq!(find(b"xxabcab", b"abd", 0), None);
        assert_eq!(find(b"ab", b"abd", 0), None);
    }
}
