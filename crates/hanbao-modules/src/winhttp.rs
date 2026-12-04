use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

struct WinHttpHandle(*mut core::ffi::c_void);

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

pub fn url_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for &b in input.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Perform a blocking HTTPS/HTTP GET via Windows WinHTTP (inherits system TLS & proxy).
pub fn get_text(url: &str, timeout_ms: i32, max_bytes: usize) -> Result<(u16, String), String> {
    let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err("unsupported URL scheme".to_string());
    };

    let (authority, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };

    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !h.contains(']') => (h, p.parse::<u16>().unwrap_or(if https { 443 } else { 80 })),
        _ => (authority, if https { 443 } else { 80 }),
    };

    unsafe {
        let agent = HSTRING::from("HanbaoDesktop/0.1 (Windows)");
        let session = WinHttpOpen(
            &agent,
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return Err("WinHttpOpen failed".to_string());
        }
        let _session_guard = WinHttpHandle(session);
        let _ = WinHttpSetTimeouts(session, timeout_ms, timeout_ms, timeout_ms, timeout_ms);

        let host_w = HSTRING::from(host);
        let conn = WinHttpConnect(session, &host_w, port, 0);
        if conn.is_null() {
            return Err(format!("WinHttpConnect failed for {}", host));
        }
        let _conn_guard = WinHttpHandle(conn);

        let verb_w = HSTRING::from("GET");
        let path_w = HSTRING::from(path_and_query);
        let flags = if https {
            WINHTTP_FLAG_SECURE
        } else {
            Default::default()
        };
        let req = WinHttpOpenRequest(
            conn,
            &verb_w,
            &path_w,
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        );
        if req.is_null() {
            return Err("WinHttpOpenRequest failed".to_string());
        }
        let _req_guard = WinHttpHandle(req);

        WinHttpSendRequest(req, None, None, 0, 0, 0)
            .map_err(|e| format!("WinHttpSendRequest: {e}"))?;
        WinHttpReceiveResponse(req, std::ptr::null_mut())
            .map_err(|e| format!("WinHttpReceiveResponse: {e}"))?;

        let mut status: u32 = 0;
        let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
        let mut idx: u32 = 0;
        let _ = WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32).cast()),
            &mut status_len,
            &mut idx,
        );

        let mut body = Vec::new();
        loop {
            let mut avail: u32 = 0;
            WinHttpQueryDataAvailable(req, &mut avail)
                .map_err(|e| format!("WinHttpQueryDataAvailable: {e}"))?;
            if avail == 0 {
                break;
            }
            let to_read = (avail as usize).min(64 * 1024);
            let mut chunk = vec![0u8; to_read];
            let mut read: u32 = 0;
            WinHttpReadData(req, chunk.as_mut_ptr().cast(), to_read as u32, &mut read)
                .map_err(|e| format!("WinHttpReadData: {e}"))?;
            if read == 0 {
                break;
            }
            if body.len() + (read as usize) > max_bytes {
                return Err("response exceeded max_bytes".to_string());
            }
            body.extend_from_slice(&chunk[..read as usize]);
        }

        let text = String::from_utf8_lossy(&body).to_string();
        Ok((status as u16, text))
    }
}
