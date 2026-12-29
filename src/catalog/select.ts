import type { StoredAccount } from '../types';
import type { AccountFilterState, LimitFilterValue } from '../types/accountFilters';
import { getAccountSubscriptionBucket, getConfirmedPlan } from '../utils/accountStatus';
import { isCatalogAttention } from '../utils/accountCatalog';

function matchesLimitFilter(
  value: number | undefined,
  filter: LimitFilterValue
): boolean {
  if (filter === 'all') return true;
  if (typeof value !== 'number') return false;
  if (filter === '0-33') return value <= 33;
  if (filter === '33-66') return value > 33 && value <= 66;
  return value > 66;
}

// One pass keeps card order stable while computing counts for the unfiltered collection.
export function selectCatalog(accounts: StoredAccount[], now: number, filters: AccountFilterState, query: string, attentionOnly: boolean) {
  const plans = new Set<string>();
  const search = query.trim().toLocaleLowerCase();
  const sortedAccounts: StoredAccount[] = [];
  let attentionCount = 0;
  for (const account of accounts) {
    const plan = getConfirmedPlan(account, now);
    plans.add(plan ?? 'unknown');
    const needsAction = isCatalogAttention(account, now);
    if (needsAction) attentionCount++;
    if (attentionOnly && !needsAction) continue;
    if (filters.plan !== 'all' && (plan ?? 'unknown') !== filters.plan) continue;
    if (filters.expiry !== 'all' && getAccountSubscriptionBucket(account, now) !== filters.expiry) continue;
    if (!matchesLimitFilter(account.usageInfo?.weeklyLimit?.percentLeft, filters.weekly)) continue;
    if (!matchesLimitFilter(account.usageInfo?.fiveHourLimit?.percentLeft, filters.hourly)) continue;
    const { email, workspaceName } = account.accountInfo;
    if (search && ![account.alias, email, workspaceName, plan].some(text => text?.toLocaleLowerCase().includes(search))) continue;
    sortedAccounts.push(account);
  }
  const filterCount = Object.values(filters).filter(value => value !== 'all').length;
  return { search, sortedAccounts, attentionCount, filterCount, availablePlanTypes: [...plans].sort() };
}
