# Codex Deck 项目架构

React 负责渲染和交互，Tauri 负责本机文件、网络请求与桌面生命周期。两侧通过命令交换数据，后台更新完成后以事件通知窗口重新读取快照。

```mermaid
flowchart LR
  Cards[账号卡片] --> Store[账号状态]
  Store --> Queue[前端刷新队列]
  Queue --> IPC[Tauri commands]
  IPC --> Shared[用量请求合并]
  Timer[后台调度] --> Shared
  Watch[会话监听] --> Shared
  Shared --> Quota[额度与账期解析]
  Quota --> Save[账号事务]
  Save --> Disk[(本地文件)]
  Save -. 通知窗口 .-> Store
```

## 按职责查找代码

| 任务 | 界面 | 桌面服务 |
| --- | --- | --- |
| 身份匹配、导入、备份 | [accounts](../src/accounts) | [profile](../src-tauri/src/profile.rs) 和 [account_store](../src-tauri/src/account_store.rs) |
| 额度和订阅 | [sync](../src/sync) | [quotas](../src-tauri/src/quotas.rs)、[billing](../src-tauri/src/billing.rs) 和 [usage_api](../src-tauri/src/usage_api.rs) |
| 刷新与会话 | [useAutoRefresh](../src/hooks/useAutoRefresh.ts) | [scheduler](../src-tauri/src/scheduler.rs)、[session_sync](../src-tauri/src/session_sync.rs) 和 [usage_refresh](../src-tauri/src/usage_refresh.rs) |
| 窗口与托盘 | [shell](../src/shell) | [window](../src-tauri/src/window.rs) 和 [instance](../src-tauri/src/instance.rs) |
| 卡片与筛选 | [catalog](../src/catalog) | [accounts](../src-tauri/src/accounts.rs) |
| 五小时计划 | [FiveHourControl](../src/components/FiveHourControl.tsx) | [five_hour](../src-tauri/src/five_hour.rs) |

## 修改时需要保持的行为

1. **身份匹配**　已知工作区不同的两个账号不能仅因邮箱相同而合并。匹配分数相同时，桌面同步优先保持当前账号，导入优先选择较新的记录。
2. **并发刷新**　同一账号的排队请求合并。手动刷新可以提前处理已排队的任务。代理配置或登录快照发生变化后，旧响应不得覆盖新状态。
3. **时间边界**　显示时钟只更新界面。后台调度器按周期与已知重置时间选择复查时机，系统休眠后跳过积压的定时事件。
4. **文件提交**　[持久化模块](../src-tauri/src/persistence.rs) 在目标目录准备临时文件，写入并同步后对照上一次内容。如果检测到其他写入，返回冲突，避免直接覆盖。
5. **敏感信息**　测试使用隔离目录与示例数据。截图、日志和提交内容均不应包含真实凭据。
