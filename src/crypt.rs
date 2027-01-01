//! Encryption, all of it done by Windows.
use crate::fail;
use sha2::{Digest, Sha256};
use std::ffi::c_void;
use std::io;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::*;

pub fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut b = [0u8; N];
    // SAFETY: the pointer and length describe `b`.
    match unsafe { BCryptGenRandom(null_mut(), b.as_mut_ptr(), N as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) } {
        0 => Ok(b),
        _ => Err(fail("Windows gave no random numbers")),
    }
}

/// Encrypts or decrypts with Windows' own key for this user account.
pub fn windows_seal(data: &[u8], purpose: &[u8], open: bool) -> io::Result<Vec<u8>> {
    let blob = |b: &[u8]| CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 };
    let (input, purpose) = (blob(data), blob(purpose));
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    // SAFETY: the blobs describe slices that outlive the calls. Windows allocates the result, which is copied and freed.
    unsafe {
        let ok = if open {
            CryptUnprotectData(&input, null_mut(), &purpose, null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptProtectData(&input, null(), &purpose, null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok == 0 {
            return Err(fail("Windows couldn't open this. It was made on another PC or in another Windows account."));
        }
        let copy = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as *mut c_void);
        Ok(copy)
    }
}

/// AES-256-GCM. Opening fails if the key is wrong or a single bit was changed.
pub fn gcm(secret: &[u8; 32], data: &[u8], nonce: &mut [u8; 12], tag: &mut [u8; 16], open: bool) -> Option<Vec<u8>> {
    // SAFETY: all-zero is a valid value for this plain structure.
    let mut info: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32;
    info.dwInfoVersion = 1;
    (info.pbNonce, info.cbNonce) = (nonce.as_mut_ptr(), 12);
    (info.pbTag, info.cbTag) = (tag.as_mut_ptr(), 16);
    let (mut out, mut size, mut key) = (vec![0u8; data.len()], 0, null_mut());
    // SAFETY: `info`, `data` and `out` outlive the calls, and GCM writes exactly as many bytes as it reads.
    unsafe {
        if BCryptGenerateSymmetricKey(BCRYPT_AES_GCM_ALG_HANDLE, &mut key, null_mut(), 0, secret.as_ptr(), 32, 0) != 0 {
            return None;
        }
        let (info, length) = (&info as *const _ as *const c_void, data.len() as u32);
        let status = if open {
            BCryptDecrypt(key, data.as_ptr(), length, info, null_mut(), 0, out.as_mut_ptr(), length, &mut size, 0)
        } else {
            BCryptEncrypt(key, data.as_ptr(), length, info, null_mut(), 0, out.as_mut_ptr(), length, &mut size, 0)
        };
        BCryptDestroyKey(key);
        (status == 0 && size == length).then_some(out)
    }
}

/// How Chromium browsers store a secret: a version, 12 random bytes, the secret, and 16 bytes of proof.
/// Only version 10 is handled. Version 20 is sealed for one browser alone, and that is respected.
const V10: &[u8] = b"v10";
pub fn browser_open(key: &[u8; 32], data: &[u8]) -> Option<Vec<u8>> {
    let rest = data.strip_prefix(V10).filter(|r| r.len() >= 28)?;
    let (head, tail) = rest.split_at(rest.len() - 16);
    gcm(key, &head[12..], &mut head[..12].try_into().ok()?, &mut tail.try_into().ok()?, true)
}
pub fn browser_seal(key: &[u8; 32], data: &[u8]) -> Option<Vec<u8>> {
    let (mut nonce, mut tag) = (random::<12>().ok()?, [0u8; 16]);
    let secret = gcm(key, data, &mut nonce, &mut tag, false)?;
    Some([V10, &nonce, &secret, &tag].concat())
}

/// The key itself, from the text browsers keep in "Local State".
pub fn browser_key(text: &str) -> Option<[u8; 32]> {
    let sealed = unbase64(text)?;
    windows_seal(sealed.strip_prefix(b"DPAPI")?, b"", true).ok()?.try_into().ok()
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

/// HMAC-SHA-256 with an empty key, which is what Chromium uses for its settings.
pub fn hmac(data: &[u8]) -> [u8; 32] {
    sha256(&[&[0x5c; 64][..], &sha256(&[&[0x36; 64][..], data].concat())].concat())
}

pub fn unbase64(text: &str) -> Option<Vec<u8>> {
    let (mut out, mut bits, mut have) = (Vec::with_capacity(text.len() * 3 / 4), 0u32, 0);
    for c in text.trim_end_matches('=').bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | v as u32;
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_answers() {
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        assert_eq!(hex(&hmac(b"")), "b613679a0814d9ec772f95d778c35fc5ff1697c493715653c6c712144292c5ad");
        assert_eq!(unbase64("UmVhZCBtZQ==").unwrap(), b"Read me");
        assert!(unbase64("a b").is_none());
    }

    #[test]
    fn browser_secrets_open_again() {
        let key = random::<32>().unwrap();
        let sealed = browser_seal(&key, b"secret").unwrap();
        assert_eq!(browser_open(&key, &sealed).unwrap(), b"secret");
        assert!(browser_open(&[0; 32], &sealed).is_none());
        assert!(browser_open(&key, b"v20 something that is sealed for another browser").is_none());
    }
}
