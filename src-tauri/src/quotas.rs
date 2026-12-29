use crate::billing::SubscriptionObservation;
use crate::clock::normalize_unix_timestamp_ms;
use serde::Serialize;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Serialize, Clone)]
pub struct UsageData {
    pub five_hour_percent_left: Option<f64>,
    pub five_hour_reset_time_ms: Option<i64>,
    pub weekly_percent_left: Option<f64>,
    pub weekly_reset_time_ms: Option<i64>,
    pub code_review_percent_left: Option<f64>,
    pub code_review_reset_time_ms: Option<i64>,
    pub last_updated: String,
    pub source_file: Option<String>,
}

#[derive(Debug, Serialize, Clone)]
pub struct UsageResult {
    pub status: String,
    pub message: Option<String>,
    pub plan_type: Option<String>,
    pub usage: Option<UsageData>,
    pub subscription: Option<SubscriptionObservation>,
}

pub(crate) fn validate_used_percent(value: f64) -> Result<f64, String> {
    if value.is_nan() || value < 0.0 || value > 100.0 {
        return Err("Invalid used_percent in rate_limits".to_string());
    }
    Ok(value)
}

#[derive(Debug)]
pub(crate) struct ParsedLimit {
    pub(crate) percent_left: f64,
    pub(crate) reset_time_ms: i64,
    pub(crate) window_minutes: Option<u32>,
}

#[derive(Debug, Default)]
pub(crate) struct ParsedUsageLimits {
    pub(crate) five_hour: Option<ParsedLimit>,
    pub(crate) weekly: Option<ParsedLimit>,
}

pub(crate) fn json_to_f64(value: &serde_json::Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_i64().map(|v| v as f64))
        .or_else(|| value.as_str().and_then(|s| s.parse::<f64>().ok()))
}

pub(crate) fn json_to_i64(value: &serde_json::Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_u64().and_then(|v| i64::try_from(v).ok()))
        .or_else(|| value.as_f64().map(|v| v.round() as i64))
        .or_else(|| value.as_str().and_then(|s| s.parse::<i64>().ok()))
}

pub(crate) fn extract_reset_time_ms(value: &serde_json::Value) -> Option<i64> {
    let direct_fields = [
        "reset_at_ms",
        "resets_at_ms",
        "reset_time_ms",
        "reset_at",
        "resets_at",
        "reset",
    ];

    for field in direct_fields.iter() {
        if let Some(raw) = value.get(*field).and_then(json_to_i64) {
            return Some(raw);
        }
    }

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0);

    if let Some(seconds) = value.get("reset_in_seconds").and_then(json_to_i64) {
        return Some(now_ms.saturating_add(seconds.saturating_mul(1000)));
    }

    if let Some(seconds) = value.get("reset_after_seconds").and_then(json_to_i64) {
        return Some(now_ms.saturating_add(seconds.saturating_mul(1000)));
    }

    if let Some(seconds) = value.get("reset_in").and_then(json_to_i64) {
        return Some(now_ms.saturating_add(seconds.saturating_mul(1000)));
    }

    None
}

pub(crate) fn parse_rate_limit_entry(value: &serde_json::Value) -> Result<ParsedLimit, String> {
    let used_percent = value
        .get("used_percent")
        .or_else(|| value.get("usedPercent"))
        .and_then(json_to_f64);
    let used = value.get("used").and_then(json_to_f64);
    let remaining = value.get("remaining").and_then(json_to_f64);
    let limit = value
        .get("limit")
        .or_else(|| value.get("total"))
        .or_else(|| value.get("capacity"))
        .and_then(json_to_f64);

    let percent_left = if let Some(used_percent) = used_percent {
        let used_norm = if used_percent <= 1.0 && used_percent.fract() != 0.0 {
            used_percent * 100.0
        } else {
            used_percent
        };
        100.0 - used_norm
    } else if let (Some(remaining), Some(limit)) = (remaining, limit) {
        if limit <= 0.0 {
            return Err("Invalid limit value".to_string());
        }
        (remaining / limit) * 100.0
    } else if let (Some(used), Some(limit)) = (used, limit) {
        if limit <= 0.0 {
            return Err("Invalid limit value".to_string());
        }
        100.0 - (used / limit) * 100.0
    } else {
        return Err("Missing usage fields in rate_limit entry".to_string());
    };

    let raw_reset =
        extract_reset_time_ms(value).ok_or_else(|| "Missing reset timestamp".to_string())?;
    let reset_time_ms = normalize_unix_timestamp_ms(raw_reset)?;

    let window_minutes = value
        .get("window_minutes")
        .and_then(json_to_i64)
        .and_then(|v| u32::try_from(v).ok())
        .or_else(|| {
            value
                .get("window_seconds")
                .and_then(json_to_i64)
                .and_then(|v| u32::try_from(v / 60).ok())
        })
        .or_else(|| {
            value
                .get("limit_window_seconds")
                .and_then(json_to_i64)
                .and_then(|v| u32::try_from(v / 60).ok())
        });

    Ok(ParsedLimit {
        percent_left: percent_left.clamp(0.0, 100.0),
        reset_time_ms,
        window_minutes,
    })
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LimitKind {
    FiveHour,
    Weekly,
}

pub(crate) fn detect_limit_kind(
    value: &serde_json::Value,
    window_minutes: Option<u32>,
) -> Option<LimitKind> {
    if let Some(kind) = value
        .get("type")
        .and_then(|v| v.as_str())
        .or_else(|| value.get("name").and_then(|v| v.as_str()))
    {
        let kind_lower = kind.to_lowercase();
        if kind_lower.contains("week") {
            return Some(LimitKind::Weekly);
        }
        if kind_lower.contains("five") || kind_lower.contains("5h") || kind_lower.contains("hour") {
            return Some(LimitKind::FiveHour);
        }
    }

    if let Some(minutes) = window_minutes {
        if minutes <= 360 {
            return Some(LimitKind::FiveHour);
        }
        if minutes >= 10080 {
            return Some(LimitKind::Weekly);
        }
    }

    None
}

pub(crate) fn assign_parsed_limit(
    limits: &mut ParsedUsageLimits,
    entry: &serde_json::Value,
) -> Result<(), String> {
    let parsed = parse_rate_limit_entry(entry)?;
    match detect_limit_kind(entry, parsed.window_minutes) {
        Some(LimitKind::FiveHour) => limits.five_hour = Some(parsed),
        Some(LimitKind::Weekly) => limits.weekly = Some(parsed),
        None => {
            if limits.five_hour.is_none() {
                limits.five_hour = Some(parsed);
            } else if limits.weekly.is_none() {
                limits.weekly = Some(parsed);
            }
        }
    }

    Ok(())
}

pub(crate) fn parse_rate_limits(value: &serde_json::Value) -> Result<ParsedUsageLimits, String> {
    let mut limits = ParsedUsageLimits::default();
    let mut handled_explicit_entries = false;

    for key in ["primary", "secondary", "primary_window", "secondary_window"] {
        if let Some(entry) = value.get(key).filter(|entry| !entry.is_null()) {
            handled_explicit_entries = true;
            assign_parsed_limit(&mut limits, entry)?;
        }
    }

    if !handled_explicit_entries {
        let entries = value
            .get("limits")
            .and_then(|v| v.as_array())
            .cloned()
            .or_else(|| value.as_array().cloned())
            .ok_or_else(|| "Missing rate_limit entries".to_string())?;

        for entry in entries.iter() {
            assign_parsed_limit(&mut limits, entry)?;
        }
    }

    if limits.five_hour.is_none() && limits.weekly.is_none() {
        return Err("Missing usable rate_limit data".to_string());
    }

    Ok(limits)
}

pub(crate) fn parse_optional_rate_limit(value: &serde_json::Value) -> Option<ParsedLimit> {
    if let Some(primary) = value.get("primary") {
        return parse_rate_limit_entry(primary).ok();
    }

    if let Some(primary) = value.get("primary_window") {
        return parse_rate_limit_entry(primary).ok();
    }

    if let Some(entries) = value.get("limits").and_then(|v| v.as_array()) {
        return entries
            .first()
            .and_then(|entry| parse_rate_limit_entry(entry).ok());
    }

    if let Some(entries) = value.as_array() {
        return entries
            .first()
            .and_then(|entry| parse_rate_limit_entry(entry).ok());
    }

    parse_rate_limit_entry(value).ok()
}
