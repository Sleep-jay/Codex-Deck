//! 同一账号、同一登录快照及代理路由只发出一次请求；不同账号独立完成。
use crate::quotas::UsageResult;
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, SystemTime};
use tokio::sync::OnceCell;

pub(super) const MAX_BACKGROUND: usize = 3;
const USAGE_TIMEOUT: Duration = Duration::from_secs(12);
const REFRESH_TIMEOUT: Duration = Duration::from_secs(15);
type FetchResult = Result<UsageResult, String>;
type Pending = OnceCell<FetchResult>;
type Registry = Mutex<HashMap<Key, Weak<Pending>>>;
static FLIGHTS: OnceLock<Registry> = OnceLock::new();

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    account_id: String,
    proxy_enabled: Option<bool>,
    proxy_url: Option<String>,
    proxy_mode: Option<String>,
    modified: Option<SystemTime>,
}

async fn shared(
    key: Key,
    deadline: Duration,
    fetch: impl Future<Output = FetchResult>,
) -> FetchResult {
    let flights = FLIGHTS.get_or_init(Mutex::default);
    let pending = {
        let mut entries = flights.lock().map_err(|_| "用量请求暂不可用。")?;
        entries.retain(|_, item| item.strong_count() > 0);
        if let Some(item) = entries.get(&key).and_then(Weak::upgrade) {
            item
        } else {
            let item = Arc::new(Pending::new());
            entries.insert(key.clone(), Arc::downgrade(&item));
            item
        }
    };
    let result = pending
        .get_or_init(|| async move {
            match tokio::time::timeout(deadline, fetch).await {
                Ok(result) => result,
                Err(_) => Ok(UsageResult {
                    status: "error".to_owned(),
                    message: Some("刷新超时，请稍后重试。".to_owned()),
                    plan_type: None,
                    usage: None,
                    subscription: None,
                }),
            }
        })
        .await
        .clone();
    if let Ok(mut entries) = flights.lock() {
        // 后来的调用可能已建立了新一轮请求，旧等待者不得将其清除。
        if entries
            .get(&key)
            .is_some_and(|v| v.as_ptr() == Arc::as_ptr(&pending))
        {
            entries.remove(&key);
        }
    }
    result
}

pub(super) async fn request(
    account_id: String,
    proxy_enabled: Option<bool>,
    proxy_url: Option<String>,
    proxy_mode: Option<String>,
) -> FetchResult {
    if crate::profile::fixture_root()?.is_some() {
        return Err("隔离测试模式禁止发起账号网络请求。".into());
    }
    let modified = std::fs::metadata(crate::profile::get_account_auth_path(&account_id)?)
        .and_then(|metadata| metadata.modified())
        .ok();
    let key = Key {
        account_id: account_id.clone(),
        proxy_enabled,
        proxy_url: proxy_url.clone(),
        proxy_mode: proxy_mode.clone(),
        modified,
    };
    shared(key, REFRESH_TIMEOUT, async move {
        let checked_at = crate::clock::now_epoch_ms_string();
        // Fetch the selected account's billing period independently of quota.
        let mut metadata_job = tokio::task::JoinSet::new();
        metadata_job.spawn(crate::billing::subscription_metadata(
            account_id.clone(),
            proxy_enabled,
            proxy_url.clone(),
            proxy_mode.clone(),
        ));
        let usage = tokio::time::timeout(
            USAGE_TIMEOUT,
            crate::usage_api::fetch_codex_wham_usage(
                account_id.clone(),
                proxy_enabled,
                proxy_url,
                proxy_mode,
            ),
        )
        .await;
        let metadata = match metadata_job.join_next().await {
            Some(Ok(value)) => value,
            _ => Err("计划同步未完成。".into()),
        };
        let mut usage = match usage {
            Ok(Ok(value)) => value,
            Ok(Err(message)) => UsageResult {
                status: "error".into(),
                message: Some(message),
                plan_type: None,
                usage: None,
                subscription: None,
            },
            Err(_) => UsageResult {
                status: "error".into(),
                message: Some("刷新超时，请稍后重试。".into()),
                plan_type: None,
                usage: None,
                subscription: None,
            },
        };
        let current_modified =
            std::fs::metadata(crate::profile::get_account_auth_path(&account_id)?)
                .and_then(|metadata| metadata.modified())
                .ok();
        let observation = if current_modified != modified {
            // A login snapshot changed while requests were in flight; don't report its old plan.
            Err("账号登录信息已更新，请刷新。".into())
        } else {
            metadata
        };
        usage.subscription = Some(crate::billing::SubscriptionObservation::from_metadata(
            observation,
            checked_at,
        ));
        Ok(usage)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn key(id: &str) -> Key {
        Key {
            account_id: id.to_string(),
            proxy_enabled: None,
            proxy_url: None,
            proxy_mode: None,
            modified: None,
        }
    }
    fn result() -> FetchResult {
        Ok(UsageResult {
            status: "ok".into(),
            message: None,
            plan_type: None,
            usage: None,
            subscription: None,
        })
    }

    #[test]
    fn duplicate_and_independent_requests_have_separate_lifecycles() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        runtime.block_on(async {
            let hits = Arc::new(AtomicUsize::new(0));
            let release = Arc::new(tokio::sync::Notify::new());
            let mut tasks = tokio::task::JoinSet::new();
            for _ in 0..4 {
                let hits = hits.clone();
                let release = release.clone();
                tasks.spawn(shared(key("one"), Duration::from_secs(3), async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    release.notified().await;
                    result()
                }));
            }
            tokio::task::yield_now().await;
            assert_eq!(hits.load(Ordering::SeqCst), 1);
            assert_eq!(
                shared(key("two"), Duration::from_secs(1), async { result() })
                    .await
                    .unwrap()
                    .status,
                "ok"
            );
            let mut changed = key("one");
            changed.proxy_mode = Some("direct".into());
            assert_eq!(
                shared(changed, Duration::from_secs(1), async { result() })
                    .await
                    .unwrap()
                    .status,
                "ok"
            );
            release.notify_waiters();
            while let Some(done) = tasks.join_next().await {
                assert_eq!(done.unwrap().unwrap().status, "ok");
            }
            assert_eq!(hits.load(Ordering::SeqCst), 1);
        });
    }

    #[test]
    fn hanging_work_has_a_deadline_and_retry_is_possible() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        runtime.block_on(async {
            let slow = shared(
                key("timeout"),
                Duration::from_millis(15),
                std::future::pending(),
            )
            .await
            .unwrap();
            assert_eq!(slow.status, "error");
            let retry = shared(key("timeout"), Duration::from_secs(1), async { result() })
                .await
                .unwrap();
            assert_eq!(retry.status, "ok");
        });
    }
}
