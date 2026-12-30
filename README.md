<p align="center">
  <img src="./docs/images/cover.svg" alt="Codex Deck · 账号台" width="100%">
</p>

<p align="center"><strong>一个窗口，看清所有 Codex 账号的额度、重置时间和订阅账期。</strong></p>
<p align="center">
  <a href="#快速开始">快速开始</a>　·　
  <a href="#同步机制">同步机制</a>　·　
  <a href="./docs/DEVELOPMENT.md">构建与测试</a>　·　
  <a href="./docs/ARCHITECTURE.md">项目架构</a>　·　
  <a href="./docs/README.en.md">English</a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./docs/images/dark.png">
  <img src="./docs/images/light.png" alt="三个账号并排展示订阅倒计时、额度和重置时间" width="100%">
</picture>

<p align="center"><sub>Windows x64　 /　 22 种语言　 /　 <a href="./docs/images/light.png">浅色预览</a>　·　<a href="./docs/images/dark.png">深色预览</a>　 /　 图中为示例数据</sub></p>

## 快速开始

1. 从 [Releases](https://github.com/Sleep-jay/Codex-Deck/releases) 获取已发布版本。下载的是源码包时，请按[构建指南](./docs/DEVELOPMENT.md)生成 Windows 应用。
2. 打开 **添加账号**，使用快速登录、读取当前 Codex 登录，或从本机导入 `auth.json`。
3. 在卡片右下角选择 **切换**。如果启用了自动重启，请先保存 Codex 桌面端的工作。

快速登录会在独立目录中完成授权。取消登录会保留当前账号。如果旧版已提示某个账号需要重新登录，请在升级后为该账号重新授权一次。

> [!TIP]
> 按 **Ctrl + F** 搜索邮箱或别名。想找一个能继续工作的账号，可以按五小时和每周剩余额度筛选。刷新时卡片保持原有顺序。

## 读懂一张卡片

| 位置 | 能看到什么 |
| --- | --- |
| 顶部 | 账号别名、邮箱、套餐及当前使用状态。选择「需要处理」可以集中查看异常账号。 |
| 中部 | 订阅剩余时间，右侧标明续费或到期日期。若只有历史记录，卡片会说明日期来源。 |
| 三列额度 | 五小时、每周和代码审查各自的剩余百分比、重置倒计时与本地时间。未返回额度时显示短横线。 |
| 底部 | 最近更新时间、刷新和切换入口。Plus 账号可以打开五小时发送设置。 |

## 同步机制

- **当前账号**　跟随 Codex 会话活动刷新。开启自动刷新后，正常状态下空闲约一分钟会复查一次。
- **其他账号**　按设置的间隔复查。到达已知额度重置点或订阅边界后，会提前安排下一次检查。
- **续费确认**　收到新账期后恢复倒计时。只有 Plus 标记、没有新日期时，保留最近记录并显示待确认。
- **后台运行**　关闭窗口时可选择留在托盘。再次启动会唤回原窗口，避免重复运行后台任务。

<details>
<summary><strong>Plus 账号的五小时发送功能如何工作？</strong></summary>

可手动发送一次「1」，也可为单个账号开启自动发送。自动模式需要 Deck 保持运行。确认额度恢复后才会尝试，当前周期已经使用时会跳过。该操作使用临时会话，会消耗账号额度，服务端可能保留记录。

</details>

<details>
<summary><strong>如何切换界面语言和主题？</strong></summary>

在「设置 → 语言」中输入语言名称或代码，选中后保存。默认跟随 Windows，未适配的语言回退到英文。外观可单独选择浅色、深色或跟随系统。

简体中文 · 繁體中文 · English · 日本語 · 한국어 · Deutsch · Français · Español · Português · Italiano · Русский · العربية · Türkçe · Tiếng Việt · Bahasa Indonesia · ไทย · हिन्दी · Nederlands · Polski · Українська · فارسی · Bahasa Melayu

部分译文由机器辅助生成，欢迎通过 [Issues](https://github.com/Sleep-jay/Codex-Deck/issues) 提交校对建议。

</details>

## 本地数据

| 路径 | 用途 |
| --- | --- |
| `%LOCALAPPDATA%\codex-deck` | 账号列表、设置、会话索引与定时计划 |
| `%USERPROFILE%\.codex_deck\auths` | 各账号的登录材料 |
| `%USERPROFILE%\.codex\auth.json` | Codex 当前登录，切换账号时更新 |

> [!IMPORTANT]
> 导出的备份包含登录凭据。请勿将备份、登录文件、令牌或包含个人信息的截图提交到仓库或公开 Issue。
## 许可协议

Sleep-jay 的原创代码和文档采用 [MIT 许可证](./LICENSE)。第三方代码与依赖保留各自的版权和许可条款。

---

<p align="center"><sub>由 <a href="https://github.com/Sleep-jay">Sleep-jay</a> 维护　·　Codex Deck 是第三方桌面工具，与 OpenAI 无隶属关系。</sub></p>
