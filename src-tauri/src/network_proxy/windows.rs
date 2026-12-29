//! WinINet user settings for the active connection, including VPN-specific
//! settings. Do not consult machine-wide netsh defaults or stale parent env.
use super::policy::{static_route, Route};
use reqwest::Url;
use std::ptr::null;
use windows_sys::Win32::Foundation::{GlobalFree, ERROR_FILE_NOT_FOUND};
use windows_sys::Win32::Networking::WinHttp::*;

// SAFETY: call only with owned NUL-terminated output strings from the WinHTTP
// APIs below. Both APIs transfer ownership and require GlobalFree.
unsafe fn take_string(ptr: *mut u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0;
    while *ptr.add(len) != 0 {
        len += 1;
    }
    let value = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
    GlobalFree(ptr.cast());
    value
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn os_error() -> u32 {
    std::io::Error::last_os_error()
        .raw_os_error()
        .unwrap_or_default() as u32
}

struct Settings {
    server: String,
    bypass: String,
    script: String,
    detect: bool,
}

fn read_settings() -> Result<Settings, String> {
    let mut cfg = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
    // SAFETY: zero-initialized output; capture the OS error before any cleanup.
    unsafe {
        if WinHttpGetIEProxyConfigForCurrentUser(&mut cfg) == 0 {
            let error = os_error();
            if error != ERROR_FILE_NOT_FOUND {
                return Err(format!("无法读取当前 Windows 连接的代理设置（{error}）。"));
            }
            // A new user profile might not have any Internet Settings key yet.
            return Ok(Settings {
                server: String::new(),
                bypass: String::new(),
                script: String::new(),
                detect: false,
            });
        }
        Ok(Settings {
            server: take_string(cfg.lpszProxy),
            bypass: take_string(cfg.lpszProxyBypass),
            script: take_string(cfg.lpszAutoConfigUrl),
            detect: cfg.fAutoDetect != 0,
        })
    }
}

fn automatic(target: &Url, script: &str) -> Result<(u32, String, String), u32> {
    let target = wide(target.as_str());
    let script = wide(script);
    let mut options = WINHTTP_AUTOPROXY_OPTIONS::default();
    // Never send the logged-in user's credentials to a PAC server.
    if script.len() > 1 {
        options.dwFlags = WINHTTP_AUTOPROXY_CONFIG_URL;
        options.lpszAutoConfigUrl = script.as_ptr();
    } else {
        options.dwFlags = WINHTTP_AUTOPROXY_AUTO_DETECT;
        options.dwAutoDetectFlags = WINHTTP_AUTO_DETECT_TYPE_DHCP | WINHTTP_AUTO_DETECT_TYPE_DNS_A;
    }
    let mut info = WINHTTP_PROXY_INFO::default();
    // SAFETY: use a synchronous session on a blocking worker, and keep all
    // string buffers valid across the call. No OS/global proxy settings change.
    unsafe {
        let session = WinHttpOpen(null(), WINHTTP_ACCESS_TYPE_NO_PROXY, null(), null(), 0);
        if session.is_null() {
            return Err(os_error());
        }
        WinHttpSetTimeouts(session, 2500, 3500, 3500, 5000);
        let ok = WinHttpGetProxyForUrl(session, target.as_ptr(), &mut options, &mut info);
        let error = os_error();
        WinHttpCloseHandle(session);
        let proxy = take_string(info.lpszProxy);
        let bypass = take_string(info.lpszProxyBypass);
        if ok == 0 {
            return Err(error);
        }
        Ok((info.dwAccessType, proxy, bypass))
    }
}

fn select<F>(cfg: Settings, target: &Url, lookup: F) -> Result<Route, String>
where
    F: FnOnce(&Url, &str) -> Result<(u32, String, String), u32>,
{
    let resolve = |server: &str, bypass: &str, source| {
        static_route(
            server,
            bypass,
            target.scheme(),
            target.host_str().unwrap_or_default(),
            target.port_or_known_default().unwrap_or(443),
            source,
        )
    };
    if !cfg.script.is_empty() || cfg.detect {
        let source = if cfg.script.is_empty() { "wpad" } else { "pac" };
        match lookup(target, &cfg.script) {
            Ok((WINHTTP_ACCESS_TYPE_NO_PROXY, _, _)) => return Ok(Route::direct(source)),
            Ok((WINHTTP_ACCESS_TYPE_NAMED_PROXY, list, bypass)) if !list.trim().is_empty() => {
                return resolve(&list, &bypass, source);
            }
            Ok(_) => return Err("Windows 自动代理返回了无法识别的结果。".into()),
            // WPAD is often enabled by default even without a discovery server.
            // Use a configured fallback if available; never silently leave a
            // required PAC/explicit proxy for a direct connection on failure.
            Err(ERROR_WINHTTP_AUTODETECTION_FAILED) if cfg.script.is_empty() => {}
            Err(_) if !cfg.server.trim().is_empty() => {}
            Err(code) => {
                return Err(format!(
                    "Windows 自动代理解析失败（{code}），请检查 PAC 或改用手动代理。"
                ))
            }
        }
    }
    resolve(&cfg.server, &cfg.bypass, "windows")
}

pub(super) fn resolve(target: &Url) -> Result<Route, String> {
    select(read_settings()?, target, automatic)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn settings(script: &str, server: &str) -> Settings {
        Settings {
            server: server.into(),
            bypass: String::new(),
            script: script.into(),
            detect: true,
        }
    }

    #[test]
    fn respects_auto_results_and_limits_fallback() {
        let url = Url::parse("https://chatgpt.com/example").unwrap();
        let route = select(
            settings("https://example.test/site.pac", "proxy:3128"),
            &url,
            |target, _| {
                assert_eq!(target.path(), "/example");
                Ok((WINHTTP_ACCESS_TYPE_NO_PROXY, String::new(), String::new()))
            },
        )
        .unwrap();
        assert!(route.endpoint.is_none());
        assert_eq!(route.source, "pac");
        let route = select(settings("", "proxy:3128"), &url, |_, _| {
            Ok((
                WINHTTP_ACCESS_TYPE_NAMED_PROXY,
                "pacproxy:8888".into(),
                String::new(),
            ))
        })
        .unwrap();
        assert_eq!(route.endpoint.as_deref(), Some("pacproxy:8888"));
        let route = select(settings("", "proxy:3128"), &url, |_, _| {
            Err(ERROR_WINHTTP_AUTODETECTION_FAILED)
        })
        .unwrap();
        assert_eq!(route.endpoint.as_deref(), Some("proxy:3128"));
        assert!(select(
            settings("https://example.test/site.pac", ""),
            &url,
            |_, _| Err(12167)
        )
        .is_err());
        assert!(select(settings("", ""), &url, |_, _| Err(
            ERROR_WINHTTP_AUTODETECTION_FAILED
        ))
        .unwrap()
        .endpoint
        .is_none());
    }
}
