import { t } from '../i18n';
import type { StoredAccount } from '../types';

const DAY_IN_MS = 24 * 60 * 60 * 1000;
const HOUR_IN_MS = 60 * 60 * 1000;
export function parseSubscriptionDate(value?: string | number): Date | null {
  const trimmed = typeof value === 'number' && Number.isSafeInteger(value) ? String(value)
    : typeof value === 'string' ? value.trim() : '';
  if (!trimmed) return null;

  if (/^\d+$/.test(trimmed)) {
    let timestamp = Number(trimmed);
    if (!Number.isFinite(timestamp)) return null;
    if (trimmed.length <= 10) {
      timestamp *= 1000;
    }
    const numericDate = new Date(timestamp);
    return Number.isNaN(numericDate.getTime()) ? null : numericDate;
  }

  const calendar = /^(\d{4})-(\d{2})-(\d{2})(?:$|[T ])/i.exec(trimmed);
  if (calendar) {
    const [, year, month, day] = calendar.map(Number);
    const check = new Date(Date.UTC(year, month - 1, day));
    if (check.getUTCFullYear() !== year || check.getUTCMonth() !== month - 1 || check.getUTCDate() !== day) return null;
  }
  const parsed = new Date(trimmed);
  return Number.isNaN(parsed.getTime()) ? null : parsed;
}

export function formatSubscriptionDate(date: Date): string {
  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, '0');
  const day = String(date.getDate()).padStart(2, '0');
  const hours = String(date.getHours()).padStart(2, '0');
  const minutes = String(date.getMinutes()).padStart(2, '0');
  return `${year}-${month}-${day} ${hours}:${minutes}`;
}

const MINUTE_IN_MS = 60_000;
const MIN_REAL_TIME = 946684800000;
const MAX_REAL_TIME = 4102444800000;

export function getPreciseSubscriptionDeadline(value?: string | number): number | undefined {
  const normalized = typeof value === 'number' && Number.isSafeInteger(value) ? String(value)
    : typeof value === 'string' ? value.trim() : '';
  // Calendar dates and times without a zone are not exact instants.
  if (!/^\d{9,13}$/.test(normalized)
    && !/^\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}(?::\d{2}(?:\.\d+)?)?(?:Z|[+-]\d{2}:?\d{2})$/i.test(normalized)) return;
  const timestamp = parseSubscriptionDate(normalized)?.getTime();
  if (timestamp !== undefined && timestamp >= MIN_REAL_TIME && timestamp < MAX_REAL_TIME) return timestamp;
}

export type RemainingTime = {
  text: string;
  state: 'unknown' | 'elapsed' | 'urgent' | 'soon' | 'normal';
};

export function getRemainingTime(deadlineMs: number | undefined, nowMs: number): RemainingTime {
  if (typeof deadlineMs !== 'number' || !Number.isSafeInteger(deadlineMs)
    || deadlineMs < MIN_REAL_TIME || deadlineMs >= MAX_REAL_TIME || !Number.isFinite(nowMs)) {
    return { text: '—', state: 'unknown' };
  }
  const diff = deadlineMs - nowMs;
  if (diff <= 0) return { text: t('0分'), state: 'elapsed' };
  const total = Math.floor(diff / MINUTE_IN_MS);
  const days = Math.floor(total / 1440);
  const hours = Math.floor(total / 60) % 24;
  const minutes = total % 60;
  const two = (n: number) => String(n).padStart(2, '0');
  const text = total < 1 ? t('不到1分') : days > 0
    ? [days + t('天'), two(hours) + t('小时'), two(minutes) + t('分')].join(' ')
    : hours > 0 ? hours + t('小时 ') + two(minutes) + t('分') : minutes + t('分');
  return { text, state: diff <= HOUR_IN_MS ? 'urgent' : diff <= DAY_IN_MS ? 'soon' : 'normal' };
}

// accounts/check supplies the current subscription SKU, not billing cycle or auto-renewal.
const PLAN_FRESH_MS = 2 * HOUR_IN_MS;

export function planLabel(plan: string): string {
  const labels: Record<string, string> = { free: 'Free', plus: 'Plus', pro: 'Pro', team: 'Team', go: 'Go', business: 'Business' };
  return labels[plan] ?? plan;
}

function validPlan(value: unknown): value is string {
  return typeof value === 'string' && /^[a-z0-9_]{1,64}$/.test(value) && value !== 'unknown';
}

export function getConfirmedPlan(account: StoredAccount, nowMs: number): string | undefined {
  const observation = account.usageInfo?.subscription;
  const checkedAt = parseSubscriptionDate(observation?.checkedAt)?.getTime();
  if (observation?.status === 'confirmed' && validPlan(observation.planType)
    && checkedAt !== undefined && checkedAt <= nowMs && nowMs - checkedAt <= PLAN_FRESH_MS
    && (account.accountInfo.subscriptionRecordedAt ?? 0) <= checkedAt) {
    return observation.planType;
  }
}

export function getPlanDisplay(account: StoredAccount, nowMs: number) {
  const observation = account.usageInfo?.subscription;
  const confirmed = getConfirmedPlan(account, nowMs);
  const cached = observation?.planType;
  const loginPlan = account.accountInfo.planType;
  return {
    confirmed,
    label: confirmed ? planLabel(confirmed) : validPlan(cached) ? planLabel(cached) + t(' · 缓存')
      : validPlan(loginPlan) ? planLabel(loginPlan) + t(' · 登录记录') : t('待同步'),
    lastConfirmedAt: parseSubscriptionDate(observation?.lastConfirmedAt ?? undefined),
  };
}

export function getAccountSubscriptionBucket(account: StoredAccount, nowMs: number): 'confirmed' | 'missing' {
  return getConfirmedPlan(account, nowMs) ? 'confirmed' : 'missing';
}

export function getSubscriptionReference(account: StoredAccount) {
  const raw = account.accountInfo.subscriptionActiveUntil;
  const exactMs = getPreciseSubscriptionDeadline(raw);
  if (exactMs !== undefined) return { date: new Date(exactMs), exactMs, text: formatSubscriptionDate(new Date(exactMs)) };
  if (typeof raw === 'string' && /^\d{4}-\d{2}-\d{2}(?:[T ]\d{2}:\d{2}(?::\d{2})?)?$/.test(raw.trim())
    && parseSubscriptionDate(raw)) return { text: raw.trim().replace('T', ' ').slice(0, 16) };
  return undefined;
}
