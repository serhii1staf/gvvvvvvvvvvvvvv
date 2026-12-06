//! HTTPS-запросы через WinHTTP (встроен в Windows — без лишних библиотек и без OpenSSL).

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
    match request("GET", url, &[], None, 8000) {
        Some((200, body)) => Some(body),
        _ => None,
    }
}

/// POST JSON → (код ответа, тело). `headers` — строки вида "Authorization: Bearer …".
pub fn post_json(url: &str, headers: &[String], body: &serde_json::Value, timeout_ms: u32) -> Option<(u32, Vec<u8>)> {
    let mut h: Vec<String> = headers.to_vec();
    h.push("Content-Type: application/json".into());
    request("POST", url, &h, Some(body.to_string().as_bytes()), timeout_ms)
}

/// Любой HTTPS-запрос через WinHTTP → (код ответа, тело до 4 МБ).
pub fn request(method: &str, url: &str, headers: &[String], body: Option<&[u8]>, timeout_ms: u32) -> Option<(u32, Vec<u8>)> {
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
        let t = timeout_ms as i32;
        WinHttpSetTimeouts(s.0, 5000, 5000, t, t);
        let h = wide(host);
        let c = H(WinHttpConnect(s.0, h.as_ptr(), 443, 0));
        if c.0.is_null() {
            return None;
        }
        let verb = wide(method);
        let p = wide(path);
        let r = H(WinHttpOpenRequest(c.0, verb.as_ptr(), p.as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE));
        if r.0.is_null() {
            return None;
        }
        let mut hs = String::from("Accept: application/json, image/png, */*\r\n");
        for x in headers {
            hs.push_str(x);
            hs.push_str("\r\n");
        }
        let hdr = wide(&hs);
        let (bp, bl) = match body {
            Some(b) => (b.as_ptr() as *const c_void, b.len() as u32),
            None => (null(), 0),
        };
        if WinHttpSendRequest(r.0, hdr.as_ptr(), u32::MAX, bp, bl, bl, 0) == 0 {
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
        let mut out = Vec::new();
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            let mut n = 0u32;
            if WinHttpReadData(r.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut n) == 0 {
                break;
            }
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n as usize]);
            if out.len() > 4 << 20 {
                return None;
            }
        }
        Some((code, out))
    }
}

pub fn get_json(url: &str) -> Option<serde_json::Value> {
    serde_json::from_slice(&get(url)?).ok()
}

/// Скачать большой файл по HTTPS в `path` (WinHTTP сам идёт по перенаправлениям GitHub).
/// `progress(скачано, всего)` — всего 0, если сервер не сказал размер.
pub fn download(url: &str, path: &std::path::Path, mut progress: impl FnMut(u64, u64)) -> Result<u64, String> {
    use std::io::Write;
    let rest = url.strip_prefix("https://").ok_or("нужен https")?;
    let (host, p) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    unsafe {
        let agent = wide("AutoClicker/2 (Windows)");
        let mut s = H(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0));
        if s.0.is_null() {
            s = H(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, null(), null(), 0));
            if s.0.is_null() {
                return Err("WinHTTP не открылся".into());
            }
        }
        WinHttpSetTimeouts(s.0, 10000, 10000, 30000, 30000);
        let h = wide(host);
        let c = H(WinHttpConnect(s.0, h.as_ptr(), 443, 0));
        if c.0.is_null() {
            return Err(format!("нет связи с {host}"));
        }
        let verb = wide("GET");
        let pw = wide(p);
        let r = H(WinHttpOpenRequest(c.0, verb.as_ptr(), pw.as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE));
        if r.0.is_null() {
            return Err("запрос не создался".into());
        }
        let hdr = wide("Accept: */*\r\n");
        if WinHttpSendRequest(r.0, hdr.as_ptr(), u32::MAX, null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(r.0, null_mut()) == 0 {
            return Err(format!("нет ответа от {host}"));
        }
        let mut code = 0u32;
        let mut len = 4u32;
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, null(), &mut code as *mut u32 as _, &mut len, null_mut());
        if code != 200 {
            return Err(format!("сервер ответил {code}"));
        }
        let mut total = 0u32;
        let mut len = 4u32;
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER, null(), &mut total as *mut u32 as _, &mut len, null_mut());
        let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let mut w = std::io::BufWriter::with_capacity(1 << 20, f);
        let mut got = 0u64;
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            let mut n = 0u32;
            if WinHttpReadData(r.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut n) == 0 {
                return Err("связь оборвалась".into());
            }
            if n == 0 {
                break;
            }
            w.write_all(&buf[..n as usize]).map_err(|e| e.to_string())?;
            got += n as u64;
            progress(got, total as u64);
        }
        w.flush().map_err(|e| e.to_string())?;
        if total != 0 && got != total as u64 {
            return Err(format!("скачалось {got} из {total} байт"));
        }
        Ok(got)
    }
}
