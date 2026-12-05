//! Простой HTTPS GET через WinHTTP (встроен в Windows — без лишних библиотек и без OpenSSL).

use std::ffi::c_void;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Networking::WinHttp::*;

use crate::gfx::wide;

struct H(*mut c_void);
impl Drop for H {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

/// GET https://host/path → тело ответа (только при коде 200). Максимум 4 МБ.
pub fn get(url: &str) -> Option<Vec<u8>> {
    let rest = url.strip_prefix("https://")?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    unsafe {
        let agent = wide("AutoClicker/2 (Windows)");
        let mut s = H(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0));
        if s.0.is_null() {
            s = H(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, null(), null(), 0));
            if s.0.is_null() {
                return None;
            }
        }
        WinHttpSetTimeouts(s.0, 5000, 5000, 8000, 8000);
        let h = wide(host);
        let c = H(WinHttpConnect(s.0, h.as_ptr(), 443, 0));
        if c.0.is_null() {
            return None;
        }
        let verb = wide("GET");
        let p = wide(path);
        let r = H(WinHttpOpenRequest(c.0, verb.as_ptr(), p.as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE));
        if r.0.is_null() {
            return None;
        }
        let hdr = wide("Accept: application/json, image/png, */*\r\n");
        if WinHttpSendRequest(r.0, hdr.as_ptr(), u32::MAX, null(), 0, 0, 0) == 0 {
            return None;
        }
        if WinHttpReceiveResponse(r.0, null_mut()) == 0 {
            return None;
        }
        let mut code = 0u32;
        let mut len = 4u32;
        WinHttpQueryHeaders(
            r.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            &mut code as *mut u32 as _,
            &mut len,
            null_mut(),
        );
        if code != 200 {
            return None;
        }
        let mut out = Vec::new();
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            let mut n = 0u32;
            if WinHttpReadData(r.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut n) == 0 {
                return None;
            }
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n as usize]);
            if out.len() > 4 << 20 {
                return None;
            }
        }
        Some(out)
    }
}

pub fn get_json(url: &str) -> Option<serde_json::Value> {
    serde_json::from_slice(&get(url)?).ok()
}
