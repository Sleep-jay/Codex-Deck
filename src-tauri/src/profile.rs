use std::fs;
use std::path::PathBuf;

pub(crate) fn fixture_root() -> Result<Option<PathBuf>, String> {
    let Some(value) = std::env::var_os("CODEX_DECK_FIXTURE_ROOT") else {
        return Ok(None);
    };
    let path = PathBuf::from(value);
    if !path.is_absolute() || !path.join(".codex-deck-fixture").is_file() {
        return Err(
            "Invalid isolated fixture root: create the .codex-deck-fixture marker first".into(),
        );
    }
    Ok(Some(path))
}

pub(crate) fn profile_home() -> Result<PathBuf, String> {
    if let Some(root) = fixture_root()? {
        return Ok(root.join("home"));
    }
    dirs::home_dir().ok_or_else(|| "Cannot find home directory".to_string())
}

/// 获取应用数据目录
pub(crate) fn get_app_data_dir() -> Result<PathBuf, String> {
    if let Some(root) = fixture_root()? {
        return Ok(root.join("appdata").join("codex-deck"));
    }
    dirs::data_local_dir()
        .map(|p| p.join("codex-deck"))
        .ok_or_else(|| "Cannot find app data directory".to_string())
}

/// 获取用户目录下的 .codex_deck 目录
pub(crate) fn get_deck_dir() -> Result<PathBuf, String> {
    Ok(profile_home()?.join(".codex_deck"))
}

/// 获取accounts.json路径
pub(crate) fn get_accounts_store_path() -> Result<PathBuf, String> {
    let dir = get_app_data_dir()?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("accounts.json"))
}

/// 获取.codex/auth.json路径
pub(crate) fn get_codex_auth_path() -> Result<PathBuf, String> {
    Ok(profile_home()?.join(".codex").join("auth.json"))
}

/// 获取账号 auth 存储目录
pub(crate) fn get_auth_store_dir() -> Result<PathBuf, String> {
    let dir = get_deck_dir()?.join("auths");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// 获取指定账号 auth 文件路径
pub(crate) fn get_account_auth_path(account_id: &str) -> Result<PathBuf, String> {
    validate_key(account_id)?;
    let dir = get_auth_store_dir()?;
    Ok(dir.join(format!("{}.json", account_id)))
}

/// 读取当前Codex auth.json
#[tauri::command]
pub(crate) fn read_codex_auth() -> Result<String, String> {
    let path = get_codex_auth_path()?;

    if !path.exists() {
        return Err("Codex auth.json not found".to_string());
    }

    fs::read_to_string(&path).map_err(|e| e.to_string())
}

/// 保存指定账号 auth
#[tauri::command]
pub(crate) fn save_account_auth(account_id: String, auth_config: String) -> Result<(), String> {
    let path = get_account_auth_path(&account_id)?;
    crate::persistence::save_snapshot(&path, auth_config.as_bytes())
}

/// 读取指定账号 auth
#[tauri::command]
pub(crate) fn read_account_auth(account_id: String) -> Result<String, String> {
    let path = get_account_auth_path(&account_id)?;
    if !path.exists() {
        return Err("Account auth not found".to_string());
    }
    fs::read_to_string(&path).map_err(|e| e.to_string())
}

/// 删除指定账号 auth
#[tauri::command]
pub(crate) fn delete_account_auth(account_id: String) -> Result<(), String> {
    let path = get_account_auth_path(&account_id)?;
    if path.exists() {
        fs::remove_file(&path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// 读取文件内容
#[tauri::command]
pub(crate) fn read_file_content(file_path: String) -> Result<String, String> {
    fs::read_to_string(&file_path).map_err(|e| e.to_string())
}

/// 写入文件内容
#[tauri::command]
pub(crate) fn write_file_content(file_path: String, content: String) -> Result<(), String> {
    let path = PathBuf::from(file_path);

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    fs::write(path, content).map_err(|e| e.to_string())
}

/// 获取用户主目录
#[tauri::command]
pub(crate) fn get_home_dir() -> Result<String, String> {
    Ok(profile_home()?.to_string_lossy().into_owned())
}

pub(crate) fn validate_key(key: &str) -> Result<(), String> {
    if key.is_empty()
        || !key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        return Err("账号标识不可用".into());
    }
    Ok(())
}

#[test]
fn account_keys_are_single_components() {
    for bad in ["", "..", "a/b", "a\\b", "C:", "id.json"] {
        assert!(validate_key(bad).is_err());
    }
    assert!(validate_key("demo-1_ok").is_ok());
}
