//! This is a user-initiated export, independent of automatic detection.
//! Never freeze a PAC result or a transient system proxy in another app's .env.
use super::{endpoint, public_endpoint, Mode};
use serde::Serialize;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

#[derive(Serialize)]
pub struct SyncResult {
    path: String,
    mode: &'static str,
}

fn is_proxy_line(line: &str) -> bool {
    let Some((name, _)) = line.trim_start().split_once('=') else {
        return false;
    };
    let key = name.strip_prefix("export ").unwrap_or(name).trim();
    ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"]
        .iter()
        .any(|proxy| key.eq_ignore_ascii_case(proxy))
}

fn update(content: &str, manual: Option<&str>) -> Result<String, String> {
    let mut result = String::new();
    let eol = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let content = if let Some(body) = content.strip_prefix('\u{FEFF}') {
        result.push('\u{FEFF}');
        body
    } else {
        content
    };
    for line in content.split_inclusive('\n') {
        if !is_proxy_line(line) {
            result.push_str(line);
        }
    }
    if let Some(raw) = manual {
        let url = endpoint(raw)?;
        if !url.username().is_empty() || url.password().is_some() {
            return Err("不将含登录凭据的代理写入 Codex 的 .env 文件。".into());
        }
        let address = public_endpoint(&url);
        if !result.is_empty() && !result.ends_with(['\n', '\u{FEFF}']) {
            result.push_str(eol);
        }
        for key in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"] {
            result.push_str(&format!("{key}={address}{eol}"));
        }
    }
    Ok(result)
}

fn write_atomically(path: &Path, content: &str) -> std::io::Result<()> {
    let parent = path.parent().unwrap();
    fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(".env.codex-deck-{}.tmp", std::process::id()));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&tmp)?;
    let result = (|| {
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

pub fn sync_env(
    home: PathBuf,
    mode: Option<String>,
    enabled: Option<bool>,
    url: Option<String>,
) -> Result<SyncResult, String> {
    let mode = Mode::parse(mode.as_deref(), enabled)?;
    let path = home.join(".codex").join(".env");
    let manual = if mode == Mode::Manual {
        Some(url.as_deref().unwrap_or_default())
    } else {
        None
    };
    if path.is_symlink() {
        return Err("Codex .env 是符号链接，为保留原文件未修改。".into());
    }
    let existing = match fs::read_to_string(&path) {
        Ok(value) => value,
        Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
        Err(_) => return Err("无法读取 Codex .env，未修改原文件。".into()),
    };
    let next = update(&existing, manual)?;
    if existing != next {
        write_atomically(&path, &next).map_err(|_| "无法写入 Codex .env，未替换原文件。")?;
    }
    Ok(SyncResult {
        path: path.to_string_lossy().into_owned(),
        mode: if manual.is_some() {
            "written"
        } else {
            "cleared"
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_comments_and_non_proxy_values() {
        let original = "\u{FEFF}# comment\r\nhttp_proxy=old\r\nEXAMPLE=ok\r\nexport HTTPS_PROXY=old\r\nNO_PROXY=localhost\r\n";
        let clean = "\u{FEFF}# comment\r\nEXAMPLE=ok\r\nNO_PROXY=localhost\r\n";
        assert_eq!(update(original, None).unwrap(), clean);
        let result = update(original, Some("localhost:8888")).unwrap();
        assert!(result.starts_with(clean));
        assert_eq!(result.matches("http://localhost:8888\r\n").count(), 3);
        assert_eq!(update(&result, Some("localhost:8888")).unwrap(), result);
        assert!(update(clean, Some("http://user:demo@localhost:8888")).is_err());
        assert!(update(clean, Some("http://localhost:8888\nBAD=true")).is_err());
    }

    #[test]
    fn temp_profile_sync_and_clear() {
        let root = std::env::temp_dir().join(format!(
            "codex-deck-env-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let path = root.join(".codex").join(".env");
        let sync = |mode: &str| {
            sync_env(
                root.clone(),
                Some(mode.into()),
                Some(true),
                Some("localhost:9999".into()),
            )
            .unwrap()
        };
        assert_eq!(sync("system").mode, "cleared");
        assert!(!path.exists());
        assert_eq!(sync("manual").mode, "written");
        assert!(fs::read_to_string(&path)
            .unwrap()
            .contains("HTTPS_PROXY=http://localhost:9999"));
        sync("system");
        assert_eq!(fs::read_to_string(&path).unwrap(), "");
        fs::remove_file(&path).unwrap();
        fs::remove_dir(root.join(".codex")).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
