//! A thread can outlive the login that created it. Session events only wake a
//! scoped account refresh. They never supply values written into account storage.
use crate::{accounts::AccountSnapshot, clock::now_epoch_ms_u64};
use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
struct Window {
    minutes: u64,
    left: f64,
    reset_ms: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Hint {
    observed: u64,
    windows: Vec<Window>,
}

fn parse(line: &[u8], now: u64) -> Option<Hint> {
    if !line.windows(11).any(|v| v == b"token_count") {
        return None;
    }
    let event: Value = serde_json::from_slice(line).ok()?;
    let payload = &event["payload"];
    let rates = &payload["rate_limits"];
    if event["type"] != "event_msg"
        || payload["type"] != "token_count"
        || rates["limit_id"] != "codex"
    {
        return None;
    }
    let observed = crate::clock::subscription_instant(event["timestamp"].as_str()?)? as u64;
    if observed > now + 3000 || now.saturating_sub(observed) > 60_000 {
        return None;
    }
    let windows: Vec<_> = ["primary", "secondary"]
        .iter()
        .filter_map(|&key| {
            let window = &rates[key];
            let minutes = window["window_minutes"].as_u64()?;
            if !matches!(minutes, 300 | 10080) {
                return None;
            }
            let used =
                crate::quotas::validate_used_percent(window["used_percent"].as_f64()?).ok()?;
            let reset_ms =
                crate::clock::normalize_unix_timestamp_ms(window["resets_at"].as_i64()?).ok()?;
            Some(Window {
                minutes,
                left: (100.0 - used).round(),
                reset_ms,
            })
        })
        .collect();
    (!windows.is_empty()).then_some(Hint { observed, windows })
}

pub(super) fn read_tail(path: &Path) -> Option<Hint> {
    const MAX: u64 = 64 * 1024;
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(MAX))).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX).read_to_end(&mut bytes).ok()?;
    let now = now_epoch_ms_u64();
    bytes
        .rsplit(|b| *b == b'\n')
        .find_map(|line| parse(line, now))
}

impl Hint {
    pub(super) fn needs_sync(&self, account: &AccountSnapshot, auth: &str, now: u64) -> bool {
        if !account.is_active
            || account.account_info.account_id.as_deref() != Some(auth)
            || now.saturating_sub(self.observed) > 60_000
        {
            return false;
        }
        let Some(usage) = &account.usage_info else {
            return true;
        };
        let checked = usage
            .subscription
            .as_ref()
            .and_then(|s| s.checked_at.parse::<u64>().ok())
            .unwrap_or(0);
        if self.observed <= checked || usage.status.as_deref() != Some("ok") {
            return false;
        }
        self.windows.iter().any(|window| {
            let old = if window.minutes == 300 {
                &usage.five_hour_limit
            } else {
                &usage.weekly_limit
            };
            old.as_ref().map_or(true, |v| {
                v.percent_left != window.left || v.reset_at_ms != Some(window.reset_ms)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn changes_are_scoped_fresh_and_deduplicated() {
        let now = 1798758400000;
        let mut event = json!({"timestamp":"2026-12-31T23:06:40Z","type":"event_msg",
            "payload":{"type":"token_count","rate_limits":{"limit_id":"codex",
                "primary":{"window_minutes":300,"used_percent":40,"resets_at":1798760000}}}});
        event["timestamp"] = json!(chrono::DateTime::from_timestamp_millis(now as i64)
            .unwrap()
            .to_rfc3339());
        let bytes = serde_json::to_vec(&event).unwrap();
        let hint = parse(&bytes, now).unwrap();
        assert!(parse(&bytes, now + 61_000).is_none());
        assert!(parse(&bytes[..bytes.len() - 1], now).is_none());
        event["payload"]["rate_limits"]["limit_id"] = json!("other");
        assert!(parse(&serde_json::to_vec(&event).unwrap(), now).is_none());
        let mut account: AccountSnapshot = serde_json::from_value(json!({
            "id":"a","alias":"a","createdAt":"","updatedAt":"","isActive":true,
            "accountInfo":{"accountId":"id","email":"a@example.invalid","planType":"plus"},
            "usageInfo":{"status":"ok","fiveHourLimit":{"percentLeft":70,"resetAtMs":1798760000000_i64,"resetTime":""}}
        })).unwrap();
        assert!(hint.needs_sync(&account, "id", now));
        assert!(!hint.needs_sync(&account, "other", now));
        account.is_active = false;
        assert!(!hint.needs_sync(&account, "id", now));
        account.is_active = true;
        account
            .usage_info
            .as_mut()
            .unwrap()
            .five_hour_limit
            .as_mut()
            .unwrap()
            .percent_left = 60.0;
        assert!(!hint.needs_sync(&account, "id", now));
    }
}
