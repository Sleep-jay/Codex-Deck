import type { SubscriptionObservation, UsageInfo } from '../types';
/**
 * Rust 后端返回的用量数据结构
 */
interface RustUsageData {
  five_hour_percent_left?: number;
  five_hour_reset_time_ms?: number;
  weekly_percent_left?: number;
  weekly_reset_time_ms?: number;
  code_review_percent_left?: number;
  code_review_reset_time_ms?: number;
  last_updated: string;
}

export interface RustUsageResult {
  status:
    | 'ok'
    | 'missing_account_id'
    | 'missing_token'
    | 'no_codex_access'
    | 'no_usage'
    | 'expired'
    | 'stale_token'
    | 'forbidden'
    | 'error';
  message?: string;
  plan_type?: string;
  usage?: RustUsageData;
  subscription?: SubscriptionObservation | null;
}


const formatResetTime = (resetTimeMs: number): string | undefined => {
  if (!Number.isSafeInteger(resetTimeMs) || resetTimeMs < 946684800000 || resetTimeMs >= 4102444800000) return;
  const date = new Date(resetTimeMs);
  if (Number.isNaN(date.getTime())) return;
  const two = (value: number) => String(value).padStart(2, '0');
  return [two(date.getMonth() + 1), two(date.getDate())].join('-')
    + ' ' + [two(date.getHours()), two(date.getMinutes())].join(':');
};

const buildLimitInfo = (percentLeft?: number, resetTimeMs?: number) => {
  if (typeof percentLeft !== 'number' || !Number.isFinite(percentLeft)) return;
  const resetTime = resetTimeMs === undefined ? undefined : formatResetTime(resetTimeMs);
  return {
    percentLeft: Math.max(0, Math.min(100, Math.round(percentLeft))),
    resetTime: resetTime ?? '',
    resetAtMs: resetTime ? resetTimeMs : undefined,
  };
};

export const buildUsageInfo = (usageData: RustUsageData, planType?: string): UsageInfo => ({
  status: 'ok',
  planType,
  fiveHourLimit: buildLimitInfo(usageData.five_hour_percent_left, usageData.five_hour_reset_time_ms),
  weeklyLimit: buildLimitInfo(usageData.weekly_percent_left, usageData.weekly_reset_time_ms),
  codeReviewLimit: buildLimitInfo(usageData.code_review_percent_left, usageData.code_review_reset_time_ms),
  lastUpdated: usageData.last_updated,
});

export const buildStatusUsageInfo = (result: RustUsageResult): UsageInfo => ({
  status: result.status,
  message: result.message,
  planType: result.plan_type,
  lastUpdated: '',
});

export type RefreshStatus = 'success' | 'no-usage' | 'missing-account-id' | 'missing-token'
  | 'no-codex-access' | 'expired' | 'stale-token' | 'forbidden' | 'error' | 'skipped';
export type RefreshResult = { status: RefreshStatus; message?: string };
export type RefreshAllResult = { updated: number; missing: number; skipped: boolean };
export const statusMap: Partial<Record<RustUsageResult['status'], RefreshStatus>> = {
  no_usage: 'no-usage', missing_account_id: 'missing-account-id', missing_token: 'missing-token',
  no_codex_access: 'no-codex-access', expired: 'expired', stale_token: 'stale-token',
  forbidden: 'forbidden', error: 'error',
};
