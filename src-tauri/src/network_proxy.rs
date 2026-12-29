//! Re-resolve per request, including tray refreshes. No mutation of system
//! settings, global environment variables, or the desktop app's process.
mod env;
mod policy;
#[cfg(windows)]
mod windows;

pub use env::{sync_env, SyncResult};
use policy::{choose, Mode, Route};
use reqwest::{Client, Proxy, Url};
use serde::Serialize;
use std::time::Duration;

pub const USAGE_URL: &str = "https://chatgpt.com/backend-api/wham/usage";
pub const BILLING_URL: &str = "https://chatgpt.com/backend-api/accounts/check/v4-2023-04-27";
pub const METADATA_URL: &str = "https://chatgpt.com/backend-api/wham/accounts/check";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    mode: &'static str,
    source: &'static str,
    endpoint: Option<String>,
    summary: String,
    auto_config: bool,
}

fn endpoint(input: &str) -> Result<Url, String> {
    let value = input.trim();
    let invalid = "代理格式无效，请填写 http(s)://主机:端口 或 socks5(h)://主机:端口。";
    if value.is_empty()
        || value
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err(invalid.into());
    }
    let address = if value.contains("://") {
        value.to_owned()
    } else {
        format!("http://{value}")
    };
    let url = Url::parse(&address).map_err(|_| invalid)?;
    if !matches!(url.scheme(), "http" | "https" | "socks5" | "socks5h")
        || url.host_str().is_none()
        || !matches!(url.path(), "" | "/")
        || url.query().is_some()
        || url.fragment().is_some()
        || url.port_or_known_default().unwrap_or(0) == 0
    {
        return Err(invalid.into());
    }
    Ok(url)
}

fn public_endpoint(url: &Url) -> String {
    // Build from safe fields; never forward userinfo to the status indicator.
    format!(
        "{}://{}:{}",
        url.scheme(),
        url.host_str().unwrap_or_default(),
        url.port_or_known_default().unwrap_or(0)
    )
}

#[cfg(not(windows))]
fn environment(target: &Url) -> Result<Route, String> {
    let get = |name: &str| {
        std::env::var(name.to_lowercase())
            .or_else(|_| std::env::var(name))
            .ok()
            .filter(|text| !text.trim().is_empty())
    };
    let host = target.host_str().unwrap_or_default().to_ascii_lowercase();
    let port = target.port_or_known_default().unwrap_or_default();
    if let Some(list) = get("NO_PROXY") {
        if list.split(',').any(|raw| {
            let rule = raw.trim().trim_start_matches('.').to_ascii_lowercase();
            rule == "*"
                || rule == host
                || rule == format!("{host}:{port}")
                || host.ends_with(&format!(".{rule}"))
        }) {
            return Ok(Route::direct("bypass"));
        }
    }
    Ok(Route {
        endpoint: get("HTTPS_PROXY").or_else(|| get("ALL_PROXY")),
        source: "environment",
    })
}

async fn resolve(
    mode: Mode,
    url: Option<String>,
    target: &'static str,
    fixture: bool,
) -> Result<Route, String> {
    // Bound UI latency for slow WPAD lookups. Do not fall back to a direct
    // connection when an explicit proxy might be required.
    let worker = tokio::task::spawn_blocking(move || {
        choose(mode, url, || {
            if fixture {
                return Ok(Route::direct("fixture"));
            }
            let target = Url::parse(target).map_err(|_| "网络请求目标无效。")?;
            #[cfg(windows)]
            return windows::resolve(&target);
            #[cfg(not(windows))]
            return environment(&target);
        })
    });
    tokio::time::timeout(Duration::from_secs(12), worker)
        .await
        .map_err(|_| "读取代理超时，请检查系统自动代理配置。")?
        .map_err(|_| "无法读取代理配置。")?
}

pub async fn client(
    mode: Option<String>,
    enabled: Option<bool>,
    url: Option<String>,
    target: &'static str,
) -> Result<Client, String> {
    let route = resolve(Mode::parse(mode.as_deref(), enabled)?, url, target, false).await?;
    // Explicit direct also suppresses inherited HTTP(S)_PROXY values. A PAC
    // result is only valid for this URL, so don't redirect to a different one.
    let mut builder = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30));
    if let Some(raw) = route.endpoint {
        let address = endpoint(&raw)?;
        builder = builder.proxy(Proxy::all(address).map_err(|_| "代理地址不可用。")?);
    }
    builder
        .build()
        .map_err(|_| "网络客户端初始化失败，请检查代理设置。".into())
}

pub async fn status(
    mode: Option<String>,
    enabled: Option<bool>,
    url: Option<String>,
    fixture: bool,
) -> Result<Status, String> {
    let mode = Mode::parse(mode.as_deref(), enabled)?;
    let route = resolve(mode, url, USAGE_URL, fixture).await?;
    let endpoint = route
        .endpoint
        .as_deref()
        .map(endpoint)
        .transpose()?
        .as_ref()
        .map(public_endpoint);
    let destination = endpoint.as_deref().unwrap_or("直连");
    let summary = match route.source {
        "manual" => format!("手动代理 · {destination}"),
        "direct" => "直连".to_owned(),
        "bypass" => "系统例外 · 直连".to_owned(),
        "pac" => format!("PAC · {destination}"),
        "wpad" => format!("自动发现 · {destination}"),
        "environment" => format!("环境变量 · {destination}"),
        "fixture" => "隔离预览 · 不联网".to_owned(),
        _ => format!("跟随系统 · {destination}"),
    };
    Ok(Status {
        mode: match mode {
            Mode::System => "system",
            Mode::Manual => "manual",
            Mode::Direct => "direct",
        },
        source: route.source,
        endpoint,
        summary,
        auto_config: matches!(route.source, "pac" | "wpad"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_and_hides_userinfo() {
        assert_eq!(
            public_endpoint(&endpoint("127.0.0.1:8080").unwrap()),
            "http://127.0.0.1:8080"
        );
        assert_eq!(
            public_endpoint(&endpoint("http://demo:placeholder@localhost:7890").unwrap()),
            "http://localhost:7890"
        );
        assert_eq!(
            public_endpoint(&endpoint("socks5h://[::1]:1080").unwrap()),
            "socks5h://[::1]:1080"
        );
        for invalid in [
            "",
            "ftp://test:3128",
            "http://x:0",
            "http://x:65536",
            "http://x/\nY=3",
            "http://x/a?b",
        ] {
            assert!(endpoint(invalid).is_err());
        }
    }

    // A real HTTP request over an ephemeral loopback socket, with no user
    // profile or external network. A proxy gets absolute-form requests, while
    // a direct connection gets origin-form. Use the same listener for both.
    #[test]
    fn direct_and_manual_reach_the_intended_transport() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        for mode in ["direct", "manual"] {
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let address = listener.local_addr().unwrap();
            let target = format!("http://{address}/network-test");
            let server = std::thread::spawn(move || {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut reader = BufReader::new(&socket);
                let mut request = String::new();
                reader.read_line(&mut request).unwrap();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                }
                socket
                    .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                    .unwrap();
                request
            });
            runtime.block_on(async {
                let client = client(
                    Some(mode.into()),
                    Some(mode != "manual"),
                    Some(format!("http://{address}")),
                    USAGE_URL,
                )
                .await
                .unwrap();
                let response = client
                    .get(&target)
                    .timeout(Duration::from_secs(5))
                    .send()
                    .await
                    .unwrap();
                assert_eq!(response.status().as_u16(), 204);
            });
            let path = if mode == "direct" {
                "/network-test"
            } else {
                target.as_str()
            };
            assert_eq!(server.join().unwrap(), format!("GET {path} HTTP/1.1\r\n"));
        }
    }

    #[test]
    fn fixture_never_discovers_real_settings() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let sys = status(
                Some("system".into()),
                Some(true),
                Some("stale:8080".into()),
                true,
            )
            .await
            .unwrap();
            assert_eq!(sys.source, "fixture");
            assert_eq!(sys.mode, "system");
            assert!(sys.endpoint.is_none());
            let manual = status(
                None,
                Some(true),
                Some("http://user:demo@localhost:8899".into()),
                true,
            )
            .await
            .unwrap();
            assert_eq!(manual.mode, "manual");
            assert_eq!(manual.endpoint.as_deref(), Some("http://localhost:8899"));
            assert!(!manual.summary.contains("demo"));
        })
    }
}
