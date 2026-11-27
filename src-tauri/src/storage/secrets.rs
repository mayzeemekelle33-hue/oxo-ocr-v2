use crate::storage::app_data_dir;
use base64::Engine as _;
use std::collections::HashMap;
use std::path::PathBuf;

fn secrets_path() -> PathBuf {
    app_data_dir().join("secrets.dpapi.json")
}

#[cfg(windows)]
fn dpapi_protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    unsafe {
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: plain.len() as u32,
            pbData: plain.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(
            &in_blob,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| format!("DPAPI protect failed: {e}"))?;

        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let result = slice.to_vec();
        let _ = LocalFree(HLOCAL(out_blob.pbData as *mut core::ffi::c_void));
        Ok(result)
    }
}

#[cfg(windows)]
fn dpapi_unprotect(cipher: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    unsafe {
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: cipher.len() as u32,
            pbData: cipher.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(
            &in_blob,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| format!("DPAPI unprotect failed: {e}"))?;

        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let result = slice.to_vec();
        let _ = LocalFree(HLOCAL(out_blob.pbData as *mut core::ffi::c_void));
        Ok(result)
    }
}

#[cfg(not(windows))]
fn dpapi_protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    Ok(plain.to_vec())
}

#[cfg(not(windows))]
fn dpapi_unprotect(cipher: &[u8]) -> Result<Vec<u8>, String> {
    Ok(cipher.to_vec())
}

fn load_map() -> HashMap<String, String> {
    let path = secrets_path();
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_map(map: &HashMap<String, String>) -> Result<(), String> {
    let path = secrets_path();
    let tmp = path.with_extension("json.tmp");
    let body = serde_json::to_string_pretty(map).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, &body).map_err(|e| e.to_string())?;
    if path.exists() {
        let _ = std::fs::remove_file(&path);
    }
    std::fs::rename(&tmp, &path).or_else(|_| std::fs::write(&path, &body))
        .map_err(|e| e.to_string())
}

pub fn set_secret(key: &str, value: &str) -> Result<(), String> {
    let mut map = load_map();
    if value.trim().is_empty() {
        map.remove(key);
    } else {
        let protected = dpapi_protect(value.as_bytes())?;
        let encoded = base64::engine::general_purpose::STANDARD.encode(protected);
        map.insert(key.to_string(), encoded);
    }
    save_map(&map)
}

pub fn get_secret(key: &str) -> Option<String> {
    let map = load_map();
    let b64 = map.get(key)?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    let plain = dpapi_unprotect(&bytes).ok()?;
    String::from_utf8(plain).ok()
}

pub fn list_secret_keys() -> Vec<String> {
    load_map().into_keys().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_roundtrip() {
        let sample = b"sk-test-secret-value-12345";
        let enc = dpapi_protect(sample).expect("protect");
        assert_ne!(enc.as_slice(), sample);
        let dec = dpapi_unprotect(&enc).expect("unprotect");
        assert_eq!(dec.as_slice(), sample);
    }
}
