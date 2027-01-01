//! The database reader that comes with Windows. Browsers keep history, cookies and passwords in this format.
use crate::fail;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::io;
use std::path::Path;
use std::ptr::{null, null_mut};

type Ptr = *mut c_void;

#[link(name = "winsqlite3", kind = "raw-dylib")]
extern "system" {
    fn sqlite3_open_v2(name: *const c_char, db: *mut Ptr, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_close_v2(db: Ptr) -> c_int;
    fn sqlite3_errmsg(db: Ptr) -> *const c_char;
    fn sqlite3_prepare_v2(db: Ptr, sql: *const c_char, size: c_int, out: *mut Ptr, tail: *mut *const c_char) -> c_int;
    fn sqlite3_step(s: Ptr) -> c_int;
    fn sqlite3_finalize(s: Ptr) -> c_int;
    fn sqlite3_changes(db: Ptr) -> c_int;
    fn sqlite3_bind_int64(s: Ptr, at: c_int, v: i64) -> c_int;
    fn sqlite3_bind_text(s: Ptr, at: c_int, v: *const c_char, size: c_int, free: isize) -> c_int;
    fn sqlite3_bind_blob(s: Ptr, at: c_int, v: *const c_void, size: c_int, free: isize) -> c_int;
    fn sqlite3_column_count(s: Ptr) -> c_int;
    fn sqlite3_column_type(s: Ptr, at: c_int) -> c_int;
    fn sqlite3_column_int64(s: Ptr, at: c_int) -> i64;
    fn sqlite3_column_blob(s: Ptr, at: c_int) -> *const c_void;
    fn sqlite3_column_bytes(s: Ptr, at: c_int) -> c_int;
}

const ROW: c_int = 100;
const DONE: c_int = 101;
/// Tells the library to copy what it is given.
const COPY: isize = -1;

#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Null,
    Int(i64),
    Text(String),
    Blob(Vec<u8>),
}

impl Cell {
    pub fn int(&self) -> i64 {
        match self {
            Cell::Int(n) => *n,
            Cell::Text(s) => s.parse().unwrap_or(0),
            _ => 0,
        }
    }
    pub fn text(&self) -> &str {
        match self {
            Cell::Text(s) => s,
            _ => "",
        }
    }
    pub fn bytes(&self) -> &[u8] {
        match self {
            Cell::Blob(b) => b,
            Cell::Text(s) => s.as_bytes(),
            _ => &[],
        }
    }
}
impl From<&str> for Cell {
    fn from(s: &str) -> Cell {
        Cell::Text(s.into())
    }
}
impl From<i64> for Cell {
    fn from(n: i64) -> Cell {
        Cell::Int(n)
    }
}

pub struct Db(Ptr);

impl Db {
    /// Opens a database that exists. It is never created.
    pub fn open(file: &Path) -> io::Result<Db> {
        let name = CString::new(file.to_string_lossy().as_bytes()).map_err(|_| fail("bad file name"))?;
        let mut db = null_mut();
        // SAFETY: `name` outlives the call. The handle is closed even when opening failed, as the library asks.
        let code = unsafe { sqlite3_open_v2(name.as_ptr(), &mut db, 2, null()) };
        let db = Db(db);
        if code != 0 {
            return Err(db.problem());
        }
        Ok(db)
    }

    fn problem(&self) -> io::Error {
        if self.0.is_null() {
            return fail("The database couldn't be opened.");
        }
        // SAFETY: the library returns a zero-terminated text that is copied at once.
        fail(unsafe { CStr::from_ptr(sqlite3_errmsg(self.0)) }.to_string_lossy())
    }

    /// Runs one statement and hands over each row. Returns how many rows it changed.
    pub fn each(&self, sql: &str, with: &[Cell], mut row: impl FnMut(Vec<Cell>)) -> io::Result<i64> {
        let text = CString::new(sql).map_err(|_| fail("bad statement"))?;
        // SAFETY: every pointer is passed with its length and copied by the library. The statement is
        // released before this returns.
        unsafe {
            let mut s = null_mut();
            if sqlite3_prepare_v2(self.0, text.as_ptr(), -1, &mut s, null_mut()) != 0 {
                return Err(self.problem());
            }
            for (i, c) in with.iter().enumerate() {
                let at = i as c_int + 1;
                match c {
                    Cell::Null => 0,
                    Cell::Int(n) => sqlite3_bind_int64(s, at, *n),
                    Cell::Text(t) => sqlite3_bind_text(s, at, t.as_ptr() as _, t.len() as c_int, COPY),
                    Cell::Blob(b) => sqlite3_bind_blob(s, at, if b.is_empty() { c"".as_ptr() as _ } else { b.as_ptr() as _ }, b.len() as c_int, COPY),
                };
            }
            let code = loop {
                match sqlite3_step(s) {
                    ROW => row((0..sqlite3_column_count(s)).map(|i| cell(s, i)).collect()),
                    other => break other,
                }
            };
            let result = if code == DONE { Ok(sqlite3_changes(self.0) as i64) } else { Err(self.problem()) };
            sqlite3_finalize(s);
            result
        }
    }

    pub fn run(&self, sql: &str, with: &[Cell]) -> io::Result<i64> {
        self.each(sql, with, |_| {})
    }
    pub fn rows(&self, sql: &str, with: &[Cell]) -> io::Result<Vec<Vec<Cell>>> {
        let mut all = Vec::new();
        self.each(sql, with, |r| all.push(r))?;
        Ok(all)
    }
    /// The first value of the first row.
    pub fn one(&self, sql: &str) -> io::Result<i64> {
        Ok(self.rows(sql, &[])?.first().and_then(|r| r.first()).map_or(0, Cell::int))
    }
    pub fn columns(&self, place: &str, table: &str) -> io::Result<Vec<String>> {
        Ok(self.rows(&format!("PRAGMA {place}.table_info({table})"), &[])?.iter().map(|r| r[1].text().to_string()).collect())
    }

    /// All of it or nothing.
    pub fn together<T>(&self, work: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        self.run("BEGIN IMMEDIATE", &[])?;
        let done = work();
        self.run(if done.is_ok() { "COMMIT" } else { "ROLLBACK" }, &[])?;
        done
    }
}

/// SAFETY: `s` must be a statement standing on a row with a column `i`.
unsafe fn cell(s: Ptr, i: c_int) -> Cell {
    let bytes = || {
        let (p, n) = (sqlite3_column_blob(s, i) as *const u8, sqlite3_column_bytes(s, i) as usize);
        if p.is_null() { Vec::new() } else { std::slice::from_raw_parts(p, n).to_vec() }
    };
    match sqlite3_column_type(s, i) {
        1 | 2 => Cell::Int(sqlite3_column_int64(s, i)),
        3 => Cell::Text(String::from_utf8_lossy(&bytes()).into_owned()),
        4 => Cell::Blob(bytes()),
        _ => Cell::Null,
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        // SAFETY: the handle came from `open` and is not used again.
        unsafe { sqlite3_close_v2(self.0) };
    }
}
