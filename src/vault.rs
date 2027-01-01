//! Keeps the key to your saved passwords and cookies out of the browser's files.
//! Chromium writes that key into "Local State", where password stealers look for it. Rook puts it
//! there just before the browser starts and takes it out again as soon as the browser has read it.
use crate::crypt::{self, random, windows_seal};
use crate::{fail, profile};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::{fs, io};
use windows_sys::Win32::Security::Cryptography::{BCryptDeriveKeyPBKDF2, BCRYPT_HMAC_SHA512_ALG_HANDLE};

const ROUNDS: u32 = 1_000_000;
/// Ties the sealed file to Rook, so asking Windows to open it isn't enough by itself.
const PURPOSE: &[u8] = b"Rook browser sign-in key";

/// A password turned into a key. Slow on purpose, so guessing takes long.
struct Lock {
    salt: [u8; 16],
    rounds: u32,
    key: [u8; 32],
}

#[derive(Default)]
struct Inner {
    /// The browser's key, as the browser stores it. Empty until the browser has made one.
    key: String,
    lock: Option<Lock>,
    /// A password is needed before `key` is known.
    closed: bool,
    /// When the browser's file was last checked.
    seen: Option<std::time::SystemTime>,
}

pub struct Vault {
    file: PathBuf,
    inner: Mutex<Inner>,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(v: &Value) -> io::Result<Vec<u8>> {
    let s = v.as_str().filter(|s| s.is_ascii() && s.len() % 2 == 0).ok_or_else(damaged)?;
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| damaged())).collect()
}

fn damaged() -> io::Error {
    fail("The file with your sign-in key is damaged.")
}

impl Lock {
    fn new(password: &str, salt: [u8; 16], rounds: u32) -> io::Result<Lock> {
        let mut key = [0u8; 32];
        // SAFETY: every pointer is paired with the length of what it points to.
        let status = unsafe {
            BCryptDeriveKeyPBKDF2(BCRYPT_HMAC_SHA512_ALG_HANDLE, password.as_ptr(), password.len() as u32, salt.as_ptr(), 16, rounds.into(), key.as_mut_ptr(), 32, 0)
        };
        if status != 0 {
            return Err(fail("Windows couldn't use this password"));
        }
        Ok(Lock { salt, rounds, key })
    }
}

const KEY: &str = "encrypted_key";

impl Vault {
    pub fn open(file: PathBuf) -> io::Result<Vault> {
        let v = profile::read(&file)?;
        let mut inner = Inner { closed: v["lock"].is_object(), ..Inner::default() };
        if !inner.closed && v["key"].is_string() {
            inner.key = String::from_utf8(windows_seal(&unhex(&v["key"])?, PURPOSE, true)?).map_err(|_| damaged())?;
        }
        Ok(Vault { file, inner: Mutex::new(inner) })
    }

    /// Waiting for a password.
    pub fn closed(&self) -> bool {
        self.inner.lock().unwrap().closed
    }

    pub fn locked(&self) -> bool {
        let i = self.inner.lock().unwrap();
        i.closed || i.lock.is_some()
    }

    fn save(&self, i: &Inner) -> io::Result<()> {
        let v = match &i.lock {
            None => json!({ "key": hex(&windows_seal(i.key.as_bytes(), PURPOSE, false)?) }),
            Some(l) => {
                let (mut nonce, mut tag) = (random::<12>()?, [0u8; 16]);
                let data = crypt::gcm(&l.key, i.key.as_bytes(), &mut nonce, &mut tag, false).ok_or_else(|| fail("Windows couldn't lock your sign-in key"))?;
                json!({ "key": hex(&data), "lock": { "salt": hex(&l.salt), "rounds": l.rounds, "nonce": hex(&nonce), "tag": hex(&tag) } })
            }
        };
        profile::write(&self.file, v.to_string().as_bytes())
    }

    fn try_password(&self, password: &str) -> io::Result<Option<(Lock, String)>> {
        let v = profile::read(&self.file)?;
        let l = &v["lock"];
        let lock = Lock::new(password, unhex(&l["salt"])?.try_into().map_err(|_| damaged())?, l["rounds"].as_u64().unwrap_or(0) as u32)?;
        let mut nonce = unhex(&l["nonce"])?.try_into().map_err(|_| damaged())?;
        let mut tag = unhex(&l["tag"])?.try_into().map_err(|_| damaged())?;
        let key = crypt::gcm(&lock.key, &unhex(&v["key"])?, &mut nonce, &mut tag, true).and_then(|k| String::from_utf8(k).ok());
        Ok(key.map(|k| (lock, k)))
    }

    pub fn unlock(&self, password: &str) -> io::Result<bool> {
        let Some((lock, key)) = self.try_password(password)? else { return Ok(false) };
        *self.inner.lock().unwrap() = Inner { key, lock: Some(lock), ..Inner::default() };
        Ok(true)
    }

    /// Starts over without the old sign-ins.
    pub fn forget(&self) -> io::Result<()> {
        fs::remove_file(&self.file)?;
        *self.inner.lock().unwrap() = Inner::default();
        Ok(())
    }

    /// An empty new password takes the lock off.
    pub fn set_password(&self, old: &str, new: &str) -> io::Result<()> {
        if self.locked() && self.try_password(old)?.is_none() {
            return Err(fail("That isn\u{2019}t the current password."));
        }
        let lock = if new.is_empty() { None } else { Some(Lock::new(new, random()?, ROUNDS)?) };
        let mut i = self.inner.lock().unwrap();
        if i.closed {
            return Err(fail("Close every window, then open Rook again."));
        }
        let before = std::mem::replace(&mut i.lock, lock);
        self.save(&i).inspect_err(|_| i.lock = before)
    }

    /// The key itself, for data brought over from another browser. Nothing if there is none yet.
    pub fn secret(&self) -> Option<[u8; 32]> {
        crypt::browser_key(&self.inner.lock().unwrap().key)
    }

    /// Before the browser starts. A key that is already there was made without Rook and opens nothing old.
    pub fn put_back(&self, state: &mut Value) {
        let i = self.inner.lock().unwrap();
        if !i.key.is_empty() {
            profile::set(state, "os_crypt.encrypted_key", json!(i.key));
        }
    }

    /// Takes the key out of the browser's file. The browser keeps its own copy in memory and writes the
    /// file again now and then, so this is called for as long as it runs.
    pub fn take_out(&self, file: &Path) -> io::Result<()> {
        let changed = fs::metadata(file)?.modified()?;
        let mut i = self.inner.lock().unwrap();
        if i.seen == Some(changed) {
            return Ok(());
        }
        let mut v = profile::read(file)?;
        if let Some(key) = v["os_crypt"].as_object_mut().and_then(|o| o.remove(KEY)) {
            let key = key.as_str().unwrap_or("").to_string();
            // The key is put away safely before it is removed.
            if !i.closed && key != i.key && !key.is_empty() {
                let before = std::mem::replace(&mut i.key, key);
                self.save(&i).inspect_err(|_| i.key = before)?;
            }
            if !i.closed {
                profile::write(file, &serde_json::to_vec(&v)?)?;
            }
        }
        i.seen = fs::metadata(file)?.modified().ok();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_leaves_the_file_and_comes_back() {
        let dir = std::env::temp_dir().join(format!("rook-vault-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (file, state) = (dir.join("key.json"), dir.join("Local State"));
        fs::write(&state, r#"{"a":1,"os_crypt":{"encrypted_key":"SECRET","audit_enabled":true}}"#).unwrap();
        let v = Vault::open(file.clone()).unwrap();
        v.take_out(&state).unwrap();
        let text = fs::read_to_string(&state).unwrap() + &fs::read_to_string(&file).unwrap();
        assert!(!text.contains("SECRET") && text.contains("audit_enabled"));

        let again = |v: &Vault| {
            let mut s = json!({ "os_crypt": { "encrypted_key": "MADE WITHOUT ROOK" } });
            v.put_back(&mut s);
            s["os_crypt"]["encrypted_key"].as_str().unwrap().to_string()
        };
        assert_eq!(again(&Vault::open(file.clone()).unwrap()), "SECRET");

        v.set_password("", "a long password").unwrap();
        let v = Vault::open(file.clone()).unwrap();
        assert!(v.closed() && !v.unlock("another password").unwrap() && v.closed());
        assert!(v.unlock("a long password").unwrap() && !v.closed() && v.locked());
        assert_eq!(again(&v), "SECRET");
        assert!(v.set_password("wrong", "x").is_err());
        v.set_password("a long password", "").unwrap();
        assert_eq!(again(&Vault::open(file.clone()).unwrap()), "SECRET");
        v.forget().unwrap();
        assert!(!file.exists() && again(&v) == "MADE WITHOUT ROOK");
        fs::remove_dir_all(dir).unwrap();
    }
}
