use std::io::Write;
use std::path::Path;
use std::time::Instant;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen,
    WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_ADDREQ_FLAG_ADD,
    WINHTTP_ADDREQ_FLAG_REPLACE, WINHTTP_DECOMPRESSION_FLAG_GZIP, WINHTTP_DISABLE_REDIRECTS,
    WINHTTP_FLAG_SECURE, WINHTTP_OPTION_DECOMPRESSION, WINHTTP_OPTION_DISABLE_FEATURE,
    WINHTTP_QUERY_CONTENT_LENGTH,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_RETRY_AFTER,
    WINHTTP_QUERY_STATUS_CODE,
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

#[derive(Debug, Clone)]
pub struct HttpRequestOptions {
    pub timeout_ms: i32,
    pub max_bytes: usize,
    pub follow_redirects: bool,
    pub bypass_proxy: bool,
}

impl Default for HttpRequestOptions {
    fn default() -> Self {
        Self {
            timeout_ms: 15_000,
            max_bytes: 2 * 1024 * 1024,
            follow_redirects: false,
            bypass_proxy: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
    pub location: Option<String>,
    pub retry_after_secs: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct HttpBytesResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub location: Option<String>,
    pub retry_after_secs: Option<u64>,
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

unsafe fn query_header_string(req: *mut core::ffi::c_void, query_flag: u32) -> Option<String> {
    let mut byte_len: u32 = 0;
    let mut idx: u32 = 0;
    let _ = WinHttpQueryHeaders(req, query_flag, PCWSTR::null(), None, &mut byte_len, &mut idx);
    if byte_len == 0 || byte_len > 16 * 1024 {
        return None;
    }
    let word_len = (byte_len as usize).div_ceil(2);
    let mut buf = vec![0u16; word_len];
    let mut actual_bytes = (word_len * 2) as u32;
    let mut idx2: u32 = 0;
    if WinHttpQueryHeaders(
        req,
        query_flag,
        PCWSTR::null(),
        Some(buf.as_mut_ptr().cast()),
        &mut actual_bytes,
        &mut idx2,
    )
    .is_ok()
    {
        let chars = (actual_bytes as usize) / 2;
        let slice = &buf[..chars.min(buf.len())];
        let trimmed = String::from_utf16_lossy(slice)
            .trim_end_matches('\0')
            .trim()
            .to_string();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    } else {
        None
    }
}

fn parse_http_url(url: &str) -> Result<(bool, &str, u16, &str), String> {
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

    let (host, port) = if authority.starts_with('[') {
        if let Some(end_bracket) = authority.find(']') {
            let h = &authority[1..end_bracket];
            let port = authority[end_bracket + 1..]
                .strip_prefix(':')
                .and_then(|p| p.parse::<u16>().ok())
                .unwrap_or(if https { 443 } else { 80 });
            (h, port)
        } else {
            (authority, if https { 443 } else { 80 })
        }
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) => (
                h,
                p.parse::<u16>().unwrap_or(if https { 443 } else { 80 }),
            ),
            None => (authority, if https { 443 } else { 80 }),
        }
    };

    Ok((https, host, port, path_and_query))
}

pub fn request_bytes(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
    opts: &HttpRequestOptions,
) -> Result<HttpBytesResponse, String> {
    let (https, host, port, path_and_query) = parse_http_url(url)?;

    unsafe {
        let agent = HSTRING::from("HanbaoDesktop/1.0 (Windows)");
        let access_type = if opts.bypass_proxy {
            WINHTTP_ACCESS_TYPE_NO_PROXY
        } else {
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY
        };
        let session = WinHttpOpen(&agent, access_type, PCWSTR::null(), PCWSTR::null(), 0);
        if session.is_null() {
            return Err("WinHttpOpen failed".to_string());
        }
        let _session_guard = WinHttpHandle(session);
        let _ = WinHttpSetTimeouts(
            session,
            opts.timeout_ms,
            opts.timeout_ms,
            opts.timeout_ms,
            opts.timeout_ms,
        );

        let host_w = HSTRING::from(host);
        let conn = WinHttpConnect(session, &host_w, port, 0);
        if conn.is_null() {
            return Err(format!("WinHttpConnect failed for {}", host));
        }
        let _conn_guard = WinHttpHandle(conn);

        let verb_w = HSTRING::from(method);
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

        let decomp: u32 = WINHTTP_DECOMPRESSION_FLAG_GZIP;
        let _ = WinHttpSetOption(
            Some(req),
            WINHTTP_OPTION_DECOMPRESSION,
            Some(std::slice::from_raw_parts(
                (&decomp as *const u32).cast::<u8>(),
                std::mem::size_of::<u32>(),
            )),
        );

        if !opts.follow_redirects {
            let disable: u32 = WINHTTP_DISABLE_REDIRECTS;
            let _ = WinHttpSetOption(
                Some(req),
                WINHTTP_OPTION_DISABLE_FEATURE,
                Some(std::slice::from_raw_parts(
                    (&disable as *const u32).cast::<u8>(),
                    std::mem::size_of::<u32>(),
                )),
            );
        }

        if !headers.is_empty() {
            let mut hdr_block = String::new();
            for (k, v) in headers {
                let k_clean = k.replace(['\r', '\n'], "");
                let v_clean = v.replace(['\r', '\n'], "");
                hdr_block.push_str(&k_clean);
                hdr_block.push_str(": ");
                hdr_block.push_str(&v_clean);
                hdr_block.push_str("\r\n");
            }
            let hdr_w = HSTRING::from(hdr_block);
            WinHttpAddRequestHeaders(
                req,
                hdr_w.as_wide(),
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            )
            .map_err(|e| format!("WinHttpAddRequestHeaders: {e}"))?;
        }

        let body_bytes = body.map(|b| b.as_bytes()).unwrap_or(&[]);
        let body_ptr = if body_bytes.is_empty() {
            None
        } else {
            Some(body_bytes.as_ptr().cast())
        };
        let body_len = body_bytes.len() as u32;
        WinHttpSendRequest(req, None, body_ptr, body_len, body_len, 0)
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

        let location = query_header_string(req, WINHTTP_QUERY_LOCATION);
        let retry_after_secs = query_header_string(req, WINHTTP_QUERY_RETRY_AFTER)
            .and_then(|s| s.parse::<u64>().ok());

        let mut resp_body = Vec::new();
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
            if resp_body.len() + (read as usize) > opts.max_bytes {
                return Err("response exceeded max_bytes".to_string());
            }
            resp_body.extend_from_slice(&chunk[..read as usize]);
        }

        Ok(HttpBytesResponse {
            status: status as u16,
            body: resp_body,
            location,
            retry_after_secs,
        })
    }
}

pub fn request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
    opts: &HttpRequestOptions,
) -> Result<HttpResponse, String> {
    let resp = request_bytes(method, url, headers, body, opts)?;
    Ok(HttpResponse {
        status: resp.status,
        body: String::from_utf8_lossy(&resp.body).to_string(),
        location: resp.location,
        retry_after_secs: resp.retry_after_secs,
    })
}

/// Perform a blocking HTTPS/HTTP GET via Windows WinHTTP (inherits system TLS & proxy).
pub fn get_text(url: &str, timeout_ms: i32, max_bytes: usize) -> Result<(u16, String), String> {
    let opts = HttpRequestOptions {
        timeout_ms,
        max_bytes,
        follow_redirects: true,
        bypass_proxy: false,
    };
    let resp = request("GET", url, &[], None, &opts)?;
    Ok((resp.status, resp.body))
}

/// Stream a binary file download via Windows WinHTTP directly to `dest_path`, reporting progress.
pub fn download_file<F>(
    url: &str,
    dest_path: &Path,
    timeout_ms: i32,
    mut on_progress: F,
) -> Result<u64, String>
where
    F: FnMut(u64, u64),
{
    let (https, host, port, path_and_query) = parse_http_url(url)?;
    unsafe {
        let agent = HSTRING::from("HanbaoDesktop/1.0 (Windows)");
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

        let hdr_w = HSTRING::from("Accept: application/octet-stream\r\n");
        let _ = WinHttpAddRequestHeaders(
            req,
            hdr_w.as_wide(),
            WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
        );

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
        if !(200..300).contains(&status) {
            return Err(format!("HTTP {}", status));
        }

        let total_bytes = query_header_string(req, WINHTTP_QUERY_CONTENT_LENGTH)
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);

        if let Some(parent) = dest_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("create_dir_all failed: {e}"))?;
        }
        let mut file = std::fs::File::create(dest_path)
            .map_err(|e| format!("create file failed: {e}"))?;

        let mut downloaded: u64 = 0;
        let mut last_reported_bytes: u64 = 0;
        let mut last_reported_at = Instant::now();
        on_progress(0, total_bytes);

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
            file.write_all(&chunk[..read as usize])
                .map_err(|e| format!("write failed: {e}"))?;
            downloaded += read as u64;

            if downloaded - last_reported_bytes >= 128 * 1024
                || last_reported_at.elapsed().as_millis() >= 120
            {
                last_reported_bytes = downloaded;
                last_reported_at = Instant::now();
                on_progress(downloaded, total_bytes);
            }
        }

        file.sync_all().map_err(|e| format!("sync_all failed: {e}"))?;
        if total_bytes > 0 && downloaded != total_bytes {
            return Err(format!(
                "download truncated: expected {total_bytes} bytes, got {downloaded}"
            ));
        }
        on_progress(downloaded, total_bytes.max(downloaded));
        Ok(downloaded)
    }
}
