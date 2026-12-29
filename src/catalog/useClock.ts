import { useEffect, useState } from 'react';
import type { StoredAccount } from '../types';
import { getPreciseSubscriptionDeadline } from '../utils/accountStatus';

export function useClock(accounts: StoredAccount[]) {
  // One clock for the dashboard. Refresh quota only via the existing queue.
  const [nowMs, setNowMs] = useState(() => Date.now());
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const deadlines = accounts.flatMap(account => [
      getPreciseSubscriptionDeadline(account.accountInfo.subscriptionActiveUntil),
      account.usageInfo?.subscription?.activeUntilMs,
      account.usageInfo?.subscription?.billing?.deadlineMs,
      Number(account.usageInfo?.subscription?.checkedAt) + 7_200_001,
      account.usageInfo?.fiveHourLimit?.resetAtMs,
      account.usageInfo?.weeklyLimit?.resetAtMs,
      account.usageInfo?.codeReviewLimit?.resetAtMs,
    ]).filter((value): value is number => typeof value === 'number' && Number.isSafeInteger(value));
    const tick = () => {
      if (timer !== undefined) clearTimeout(timer);
      const now = Date.now();
      setNowMs(now);
      let next = 60_000 - now % 60_000;
      for (const deadline of deadlines) {
        if (deadline > now) {
          // Countdown minute transitions use the exact reset/expiry instant.
          if (deadline - now <= 60_000) next = Math.min(next, (deadline - now) % 1000 + 1);
          next = Math.min(next, (deadline - now) % 60_000 + 1, deadline - now);
        }
      }
      timer = setTimeout(tick, Math.max(25, next));
    };
    tick();
    window.addEventListener('focus', tick);
    document.addEventListener('visibilitychange', tick);
    return () => {
      if (timer !== undefined) clearTimeout(timer);
      window.removeEventListener('focus', tick);
      document.removeEventListener('visibilitychange', tick);
    };
  }, [accounts]);
  return nowMs;
}
