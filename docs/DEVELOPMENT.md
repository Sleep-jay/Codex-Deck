# 从源码构建

Windows x64 需要 Node.js 24 LTS 或更高版本（构建最低 22.12，运行 TypeScript 测试建议 24）、Rust stable MSVC、Visual Studio C++ 生成工具、Windows SDK 和 WebView2。

```powershell
npm ci
npm run tauri:dev
```

构建发行版和 NSIS 安装包

```powershell
npm run tauri:build
```

输出目录为 `src-tauri/target/release/bundle/nsis`。

## 测试

```powershell
npm run build
npm run lint
npm test
cargo test --manifest-path src-tauri/Cargo.toml --lib --locked
python -m pip install playwright
python tests/account-switch-ui.py
python tests/subscription-refresh-ui.py
powershell.exe -NoProfile -File src-tauri/tests/desktop-probe.ps1
```

浏览器测试使用本机 Microsoft Edge 和模拟数据。构建发行版后可运行隔离的 WebView2 测试。

```powershell
$env:DECK_TEST_EXE = Join-Path $env:TEMP 'codex-deck-subscription-fix.exe'
Copy-Item src-tauri/target/release/codex-deck.exe $env:DECK_TEST_EXE -Force
python tests/subscription-native-ui.py
```
