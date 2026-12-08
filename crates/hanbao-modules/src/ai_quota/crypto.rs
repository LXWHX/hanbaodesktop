use base64::Engine;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{
    BCryptCloseAlgorithmProvider, BCryptDecrypt, BCryptDestroyKey, BCryptGenRandom,
    BCryptGenerateSymmetricKey, BCryptOpenAlgorithmProvider, BCryptSetProperty, CryptProtectData,
    CryptUnprotectData, BCRYPT_AES_ALGORITHM, BCRYPT_ALG_HANDLE,
    BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO, BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION,
    BCRYPT_CHAINING_MODE, BCRYPT_CHAIN_MODE_GCM, BCRYPT_HANDLE, BCRYPT_KEY_HANDLE,
    BCRYPT_USE_SYSTEM_PREFERRED_RNG, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn sha256_hex(data: &[u8]) -> String {
    let bytes = sha256_bytes(data);
    let mut s = String::with_capacity(64);
    for b in bytes {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

pub fn base64url_encode(data: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(data)
}

pub fn random_bytes(len: usize) -> Result<Vec<u8>, String> {
    let mut buf = vec![0u8; len];
    let status = unsafe { BCryptGenRandom(None, &mut buf, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    if status.is_err() {
        return Err(format!("BCryptGenRandom failed: {:?}", status));
    }
    Ok(buf)
}

pub fn random_hex(n_bytes: usize) -> String {
    match random_bytes(n_bytes) {
        Ok(bytes) => bytes.iter().map(|b| format!("{:02x}", b)).collect(),
        Err(_) => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            sha256_hex(format!("fallback-{}-{}", now, std::process::id()).as_bytes())
                [..(n_bytes * 2).min(64)]
                .to_string()
        }
    }
}

pub fn dpapi_protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    unsafe {
        let mut input = CRYPT_INTEGER_BLOB {
            cbData: plain.len() as u32,
            pbData: plain.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(
            &mut input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|e| format!("CryptProtectData failed: {e}"))?;
        let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
        let result = slice.to_vec();
        let _ = LocalFree(HLOCAL(output.pbData.cast()));
        Ok(result)
    }
}

pub fn dpapi_unprotect(cipher: &[u8]) -> Result<Vec<u8>, String> {
    unsafe {
        let mut input = CRYPT_INTEGER_BLOB {
            cbData: cipher.len() as u32,
            pbData: cipher.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(
            &mut input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|e| format!("CryptUnprotectData failed: {e}"))?;
        let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
        let result = slice.to_vec();
        let _ = LocalFree(HLOCAL(output.pbData.cast()));
        Ok(result)
    }
}

struct AlgGuard(BCRYPT_ALG_HANDLE);
impl Drop for AlgGuard {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            unsafe {
                let _ = BCryptCloseAlgorithmProvider(self.0, 0);
            }
        }
    }
}

struct KeyGuard(BCRYPT_KEY_HANDLE);
impl Drop for KeyGuard {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            unsafe {
                let _ = BCryptDestroyKey(self.0);
            }
        }
    }
}

/// Decrypt AES-256-GCM where `ciphertext_and_tag` ends with a 16-byte GCM tag.
pub fn aes256_gcm_decrypt(
    key: &[u8],
    nonce: &[u8],
    ciphertext_and_tag: &[u8],
) -> Result<Vec<u8>, String> {
    if key.len() != 32 {
        return Err("invalid AES-256 key length".to_string());
    }
    if nonce.len() != 12 {
        return Err("invalid GCM nonce length".to_string());
    }
    if ciphertext_and_tag.len() < 16 {
        return Err("ciphertext too short for GCM tag".to_string());
    }
    let split = ciphertext_and_tag.len() - 16;
    let ciphertext = &ciphertext_and_tag[..split];
    let tag = &ciphertext_and_tag[split..];

    unsafe {
        let mut alg = BCRYPT_ALG_HANDLE::default();
        let st = BCryptOpenAlgorithmProvider(&mut alg, BCRYPT_AES_ALGORITHM, None, Default::default());
        if st.is_err() {
            return Err(format!("BCryptOpenAlgorithmProvider failed: {:?}", st));
        }
        let _alg_guard = AlgGuard(alg);

        // BCRYPT_CHAIN_MODE_GCM is "ChainingModeGCM\0" in UTF-16
        let mode_wide: Vec<u16> = BCRYPT_CHAIN_MODE_GCM.as_wide().iter().copied().chain(Some(0)).collect();
        let mode_bytes = std::slice::from_raw_parts(mode_wide.as_ptr().cast::<u8>(), mode_wide.len() * 2);
        let st = BCryptSetProperty(BCRYPT_HANDLE(alg.0), BCRYPT_CHAINING_MODE, mode_bytes, 0);
        if st.is_err() {
            return Err(format!("BCryptSetProperty GCM failed: {:?}", st));
        }

        let mut hkey = BCRYPT_KEY_HANDLE::default();
        let st = BCryptGenerateSymmetricKey(alg, &mut hkey, None, key, 0);
        if st.is_err() {
            return Err(format!("BCryptGenerateSymmetricKey failed: {:?}", st));
        }
        let _key_guard = KeyGuard(hkey);

        let auth_info = BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
            cbSize: std::mem::size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
            dwInfoVersion: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION,
            pbNonce: nonce.as_ptr() as *mut u8,
            cbNonce: nonce.len() as u32,
            pbAuthData: std::ptr::null_mut(),
            cbAuthData: 0,
            pbTag: tag.as_ptr() as *mut u8,
            cbTag: tag.len() as u32,
            pbMacContext: std::ptr::null_mut(),
            cbMacContext: 0,
            cbAAD: 0,
            cbData: 0,
            dwFlags: 0,
        };

        let mut out = vec![0u8; ciphertext.len()];
        let mut written: u32 = 0;
        let st = BCryptDecrypt(
            hkey,
            Some(ciphertext),
            Some((&auth_info as *const BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO).cast()),
            None,
            Some(&mut out),
            &mut written,
            Default::default(),
        );
        if st.is_err() {
            return Err(format!("BCryptDecrypt failed: {:?}", st));
        }
        out.truncate(written as usize);
        Ok(out)
    }
}

/// Decrypt an Electron/Chromium `v10` encrypted secret using the sibling `Local State` DPAPI key.
pub fn decrypt_chromium_v10(local_state_path: &Path, encrypted: &[u8]) -> Result<Vec<u8>, String> {
    if !encrypted.starts_with(b"v10") {
        return Err("unsupported secret prefix (expected v10)".to_string());
    }
    if encrypted.len() < 3 + 12 + 16 {
        return Err("v10 secret too short".to_string());
    }
    let raw_ls = fs::read_to_string(local_state_path)
        .map_err(|e| format!("read Local State {:?}: {}", local_state_path, e))?;
    let ls_json: serde_json::Value =
        serde_json::from_str(&raw_ls).map_err(|e| format!("parse Local State: {}", e))?;
    let enc_b64 = ls_json
        .pointer("/os_crypt/encrypted_key")
        .and_then(|v| v.as_str())
        .ok_or("missing os_crypt.encrypted_key in Local State")?;
    let enc_key = base64::engine::general_purpose::STANDARD
        .decode(enc_b64.trim())
        .map_err(|e| format!("base64 encrypted_key: {}", e))?;
    let dpapi_blob = enc_key
        .strip_prefix(b"DPAPI")
        .ok_or("encrypted_key missing DPAPI prefix")?;
    let aes_key = dpapi_unprotect(dpapi_blob)?;
    let nonce = &encrypted[3..15];
    let body = &encrypted[15..];
    aes256_gcm_decrypt(&aes_key, nonce, body)
}

fn sanitize_slot(slot: &str) -> String {
    slot.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub fn vault_path(base_dir: &Path, slot: &str) -> PathBuf {
    base_dir
        .join("credentials")
        .join(format!("ai-quota-{}.bin", sanitize_slot(slot)))
}

pub fn vault_write(base_dir: &Path, slot: &str, plaintext: &[u8]) -> Result<(), String> {
    let target = vault_path(base_dir, slot);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir credentials: {e}"))?;
    }
    let blob = dpapi_protect(plaintext)?;
    let tmp = target.with_file_name(format!(
        ".{}.{}.tmp",
        target.file_name().and_then(|s| s.to_str()).unwrap_or("cred"),
        std::process::id()
    ));
    {
        let mut f = fs::File::create(&tmp).map_err(|e| format!("create tmp vault: {e}"))?;
        f.write_all(&blob).map_err(|e| format!("write tmp vault: {e}"))?;
        let _ = f.sync_all();
    }
    if fs::rename(&tmp, &target).is_err() {
        if target.exists() {
            let _ = fs::remove_file(&target);
            fs::rename(&tmp, &target).map_err(|e| format!("rename vault: {e}"))?;
        } else {
            let _ = fs::remove_file(&tmp);
            return Err("rename vault failed".to_string());
        }
    }
    Ok(())
}

pub fn vault_read(base_dir: &Path, slot: &str) -> Result<Vec<u8>, String> {
    let path = vault_path(base_dir, slot);
    let cipher = fs::read(&path).map_err(|e| format!("读取凭证失败 ({:?}): {}", path, e))?;
    dpapi_unprotect(&cipher)
}

pub fn vault_delete(base_dir: &Path, slot: &str) {
    let path = vault_path(base_dir, slot);
    let _ = fs::remove_file(path);
}

pub fn decode_jwt_payload(token: &str) -> Option<serde_json::Value> {
    let part = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(part)
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(part))
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn dpapi_roundtrip_works_on_windows() {
        let msg = b"hanbao-secret-token-123";
        let enc = dpapi_protect(msg).expect("dpapi protect");
        assert_ne!(enc, msg);
        let dec = dpapi_unprotect(&enc).expect("dpapi unprotect");
        assert_eq!(dec, msg);
    }
}
