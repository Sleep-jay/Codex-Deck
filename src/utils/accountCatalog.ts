import type { StoredAccount } from '../types';
import { getConfirmedPlan } from './accountStatus';

export type CatalogSituation = 'normal' | 'auth' | 'unknown' | 'stale' | 'restricted' | 'usage_unknown';

const authIssues = new Set(['expired', 'stale_token', 'missing_token', 'missing_account_id']);

// A paid plan ending is not the same as the identity provider rejecting a login.
export function accountNeedsLogin(account: StoredAccount): boolean {
  const status = account.usageInfo?.status;
  return !!status && authIssues.has(status);
}

export const catalogSituationLabels: Record<CatalogSituation, string> = {
  normal: '正常', auth: '需登录', unknown: '计划待确认', stale: '刷新失败', restricted: '访问受限', usage_unknown: '用量未知',
};

export function getCatalogSituation(account: StoredAccount, nowMs: number): CatalogSituation {
  const status = account.usageInfo?.status;
  const observation = account.usageInfo?.subscription;
  if (accountNeedsLogin(account)) return 'auth';
  if (status === 'forbidden' || status === 'no_codex_access') return 'restricted';
  if (status === 'error' || observation?.status === 'unavailable') return 'stale';
  if (!getConfirmedPlan(account, nowMs)) return 'unknown';
  if (status && status !== 'ok') return 'usage_unknown';
  return 'normal';
}

export function isCatalogAttention(account: StoredAccount, nowMs: number): boolean {
  const status = getCatalogSituation(account, nowMs);
  return status !== 'normal';
}
