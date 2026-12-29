//! Pure selection policy, independent of the network and of the user's profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    System,
    Manual,
    Direct,
}

impl Mode {
    pub fn parse(mode: Option<&str>, enabled: Option<bool>) -> Result<Self, String> {
        match mode {
            Some("system") => Ok(Self::System),
            Some("manual") => Ok(Self::Manual),
            Some("direct") => Ok(Self::Direct),
            None if enabled == Some(true) => Ok(Self::Manual),
            None => Ok(Self::System),
            _ => Err("未知的代理模式，请在设置中重新选择。".into()),
        }
    }
}

pub struct Route {
    pub source: &'static str,
    pub endpoint: Option<String>,
}

impl Route {
    pub fn direct(source: &'static str) -> Self {
        Self {
            source,
            endpoint: None,
        }
    }
}

// Windows wildcard rules can apply to host:port as well as to the hostname.
// Use a nonrecursive matcher so a large list can't overflow the stack.
fn wildcard(pattern: &str, text: &str) -> bool {
    let (p, s) = (pattern.as_bytes(), text.as_bytes());
    let (mut i, mut j, mut star, mut saved) = (0, 0, None, 0);
    while j < s.len() {
        if i < p.len() && (p[i] == b'?' || p[i].eq_ignore_ascii_case(&s[j])) {
            i += 1;
            j += 1;
        } else if i < p.len() && p[i] == b'*' {
            star = Some(i);
            saved = j;
            i += 1;
        } else if let Some(index) = star {
            saved += 1;
            j = saved;
            i = index + 1;
        } else {
            return false;
        }
    }
    p[i..].iter().all(|&v| v == b'*')
}

fn bypass(list: &str, scheme: &str, host: &str, port: u16) -> bool {
    let authority = format!("{host}:{port}");
    list.split([';', ',', ' ', '\t']).any(|item| {
        let item = item.trim();
        if item.eq_ignore_ascii_case("<local>") {
            return !host.contains(['.', ':']);
        }
        let item = match item.split_once("://") {
            Some((protocol, rule)) if protocol.eq_ignore_ascii_case(scheme) => rule,
            Some(_) => return false,
            None => item,
        };
        let item = item.trim_end_matches('/');
        !item.is_empty() && (wildcard(item, host) || wildcard(item, &authority))
    })
}

// In WinINet's "https=host:port", https is the *destination* scheme,
// not the proxy transport. Bare host:port denotes an HTTP CONNECT proxy.
fn proxy_for(list: &str, scheme: &str) -> Result<Option<String>, String> {
    let list = list.trim();
    if list.is_empty() {
        return Ok(None);
    }
    let mut fallback = None;
    for item in list.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        if item.eq_ignore_ascii_case("DIRECT") {
            return Ok(None);
        }
        if let Some((key, value)) = item.split_once('=') {
            if key.trim().eq_ignore_ascii_case(scheme) {
                let value = value.trim();
                if value.is_empty() {
                    return Err("Windows 代理地址为空。".into());
                }
                return Ok(Some(value.to_owned()));
            }
            if key.trim().eq_ignore_ascii_case("socks") {
                let value = value.trim();
                fallback = Some(if value.contains("://") {
                    value.to_owned()
                } else {
                    format!("socks5://{value}")
                });
            }
            continue;
        }
        // WinHTTP can return a proxy list from PAC. Select the preferred
        // endpoint only; never retry via DIRECT after an explicit proxy fails.
        let mut tokens = item.split_whitespace();
        let first = tokens.next().unwrap_or_default();
        let endpoint = match first.to_ascii_uppercase().as_str() {
            "HTTP" | "PROXY" => tokens.next().unwrap_or_default().to_owned(),
            "HTTPS" => format!("https://{}", tokens.next().unwrap_or_default()),
            "SOCKS" | "SOCKS5" => format!("socks5://{}", tokens.next().unwrap_or_default()),
            _ => first.to_owned(),
        };
        if endpoint.is_empty() {
            return Err("系统代理返回了无效地址。".into());
        }
        return Ok(Some(endpoint));
    }
    Ok(fallback)
}

pub fn static_route(
    list: &str,
    exceptions: &str,
    scheme: &str,
    host: &str,
    port: u16,
    source: &'static str,
) -> Result<Route, String> {
    if bypass(exceptions, scheme, host, port) {
        return Ok(Route::direct("bypass"));
    }
    Ok(Route {
        source,
        endpoint: proxy_for(list, scheme)?,
    })
}

pub fn choose<F>(mode: Mode, manual: Option<String>, detect: F) -> Result<Route, String>
where
    F: FnOnce() -> Result<Route, String>,
{
    match mode {
        Mode::Direct => Ok(Route::direct("direct")),
        Mode::Manual => {
            let url = manual
                .filter(|s| !s.trim().is_empty())
                .ok_or("请先填写手动代理地址。")?;
            Ok(Route {
                source: "manual",
                endpoint: Some(url),
            })
        }
        Mode::System => detect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pick(list: &str, except: &str) -> Route {
        static_route(list, except, "https", "chatgpt.com", 443, "windows").unwrap()
    }

    #[test]
    fn handles_immediate_system_changes_no_manual_or_env_fallback() {
        for (value, expected) in [
            ("", None),
            ("127.0.0.1:7890", Some("127.0.0.1:7890")),
            ("https=[::1]:8081;http=127.0.0.1:8090", Some("[::1]:8081")),
            ("", None),
        ] {
            let route = choose(Mode::System, Some("old:8888".into()), || {
                Ok(pick(value, ""))
            })
            .unwrap();
            assert_eq!(route.endpoint.as_deref(), expected);
        }
        assert!(pick("http=localhost:9000", "").endpoint.is_none());
        assert_eq!(
            pick("http=proxy:8888;socks=localhost:1080", "")
                .endpoint
                .as_deref(),
            Some("socks5://localhost:1080")
        );
    }

    #[test]
    fn explicit_modes_beat_old_flags_and_never_probe_windows() {
        assert_eq!(Mode::parse(None, Some(true)).unwrap(), Mode::Manual);
        assert_eq!(Mode::parse(None, Some(false)).unwrap(), Mode::System);
        assert_eq!(
            Mode::parse(Some("system"), Some(true)).unwrap(),
            Mode::System
        );
        let direct = choose(
            Mode::parse(Some("direct"), Some(true)).unwrap(),
            Some("old:9999".into()),
            || panic!(),
        )
        .unwrap();
        assert!(direct.endpoint.is_none());
        let manual = choose(
            Mode::Manual,
            Some("http://localhost:8111".into()),
            || panic!(),
        )
        .unwrap();
        assert_eq!(manual.endpoint.as_deref(), Some("http://localhost:8111"));
        assert!(choose(Mode::Manual, None, || panic!()).is_err());
        assert!(choose(Mode::System, None, || Err("PAC failed".into())).is_err());
    }

    #[test]
    fn windows_bypass_rules() {
        for rule in [
            "CHATGPT.COM",
            "local;*.com",
            "chat?pt.com:443",
            "https://chatgpt.com",
            "*",
        ] {
            assert_eq!(pick("proxy:3128", rule).source, "bypass");
        }
        for rule in [
            "<local>",
            "chatgpt.com:80",
            "*.chatgpt.com",
            "http://chatgpt.com",
        ] {
            assert!(pick("proxy:3128", rule).endpoint.is_some());
        }
        assert!(bypass("<local>;10.*", "http", "printer", 80));
        assert!(bypass("<local>;10.*", "http", "10.77.1.42", 80));
    }

    #[test]
    fn pac_direct_and_first_proxy() {
        assert!(pick("DIRECT", "").endpoint.is_none());
        assert_eq!(
            pick("PROXY host:3128; DIRECT", "").endpoint.as_deref(),
            Some("host:3128")
        );
        assert_eq!(
            pick("HTTPS relay:443; PROXY host:3128", "")
                .endpoint
                .as_deref(),
            Some("https://relay:443")
        );
        assert_eq!(
            pick("SOCKS5 localhost:1080", "").endpoint.as_deref(),
            Some("socks5://localhost:1080")
        );
    }
}
