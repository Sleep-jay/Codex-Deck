use serde_json::{json, Value};
use std::{env, fs, path::PathBuf};

fn main() {
    let mut catalog = json!({});
    let names: Value = serde_json::from_str(include_str!("../src/languages.json")).unwrap();
    for code in names.as_object().unwrap().keys() {
        if code == "zh-CN" {
            continue;
        }
        let file = if code == "en" {
            "../src/en.json".to_owned()
        } else {
            format!("../src/locales/{code}.json")
        };
        println!("cargo:rerun-if-changed={file}");
        let all: Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
        for key in [
            "账号台",
            "打开 Codex Deck",
            "暂无账号，请先在主界面导入",
            "关闭按钮：",
            "直接退出",
            "最小化到托盘",
            "每次询问",
            "退出",
            "周",
            "审查",
            "上次 ",
            "计划待确认",
            "账期待确认",
            "待确认",
            "续费时间",
            "订阅到期",
            "记录至",
        ] {
            catalog[code][key] = all[key].clone();
        }
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("tray.json"), catalog.to_string()).unwrap();
    tauri_build::build()
}
