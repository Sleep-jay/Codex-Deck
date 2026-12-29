import { t } from '../i18n';
import { useEffect, useRef, useCallback, useState } from 'react';
import { useAccountStore } from '../stores/useAccountStore';
import { invoke } from '@tauri-apps/api/core';
import { RefreshQueue } from '../sync/RefreshQueue';
import { buildUsageInfo, buildStatusUsageInfo, statusMap, type RefreshResult, type RefreshAllResult, type RustUsageResult } from '../sync/usage';

export function useAutoRefresh() {
  const syncEnabled = useAccountStore(state => state.config.autoRefreshInterval > 0);
  const activeAccountId = useAccountStore(state => state.activeAccountId);
  const activeSnapshotAt = useAccountStore(state =>
    state.accounts.find(account => account.id === state.activeAccountId)?.accountInfo.subscriptionRecordedAt);
  const syncCurrentAccount = useAccountStore(state => state.syncCurrentAccount);
  const [queue] = useState(() => new RefreshQueue<RefreshResult>());
  const batch = useRef(false);
  const [refreshingIds, setRefreshingIds] = useState<ReadonlySet<string>>(() => new Set());
  const [isRefreshingAll, setIsRefreshingAll] = useState(false);

  const refreshSingleAccount = useCallback((accountId: string, interactive = true): Promise<RefreshResult> => {
    const run = async (): Promise<RefreshResult> => {
      const { config, updateUsage, accounts } = useAccountStore.getState();
      if (!accounts.some(account => account.id === accountId)) return { status: 'skipped' };
      const started = String(Date.now());
      let response: RustUsageResult;
      try {
        response = await invoke<RustUsageResult>('get_codex_wham_usage', {
          accountId,
          proxyMode: config.proxyMode,
          proxyEnabled: config.proxyEnabled,
          proxyUrl: config.proxyUrl,
        });
      } catch (error) {
        response = { status: 'error', message: error instanceof Error ? error.message : String(error) };
      }
      const success = response.status === 'ok' && response.usage;
      const usage = success ? buildUsageInfo(success, response.plan_type) : buildStatusUsageInfo(response);
      usage.subscription = response.subscription ?? { status: 'unavailable', checkedAt: started };
      // A response made with old network settings must not overwrite a newer view.
      const currentConfig = useAccountStore.getState().config;
      if (currentConfig.proxyMode !== config.proxyMode || currentConfig.proxyEnabled !== config.proxyEnabled
        || currentConfig.proxyUrl !== config.proxyUrl) return { status: 'skipped' };
      try {
        await updateUsage(accountId, usage);
      } catch (error) {
        return { status: 'error', message: error instanceof Error ? error.message : t('无法保存用量') };
      }
      return { status: success ? 'success' : statusMap[response.status] ?? 'error', message: response.message };
    };
    const job = queue.request(accountId, interactive, run).catch((): RefreshResult => ({ status: 'error' }));
    if (!interactive && !batch.current) return job;
    setRefreshingIds(ids => new Set(ids).add(accountId));
    return job.finally(() => {
      setRefreshingIds(ids => {
        const next = new Set(ids);
        next.delete(accountId);
        return next;
      });
    });
  }, [queue]);

  const refreshAllUsage = useCallback(async (): Promise<RefreshAllResult> => {
    const accounts = useAccountStore.getState().accounts;
    if (batch.current || !accounts.length) return { updated: 0, missing: 0, skipped: true };
    batch.current = true;
    setIsRefreshingAll(true);
    let cursor = 0;
    let updated = 0;
    let missing = 0;
    const worker = async () => {
      while (cursor < accounts.length) {
        const account = accounts[cursor++];
        const result = await refreshSingleAccount(account.id, false);
        if (result.status === 'success') updated++;
        else if (result.status !== 'skipped') missing++;
      }
    };
    try {
      await Promise.all(Array.from({ length: Math.min(2, accounts.length) }, worker));
      return { updated, missing, skipped: false };
    } finally {
      batch.current = false;
      setIsRefreshingAll(false);
    }
  }, [refreshSingleAccount]);

  useEffect(() => {
    if (!activeAccountId || !syncEnabled) return;
    const account = useAccountStore.getState().accounts.find(item => item.id === activeAccountId);
    const raw = account?.usageInfo?.lastUpdated;
    const lastUpdate = raw && /^\d+$/.test(raw) ? Number(raw) : Date.parse(raw ?? '');
    const observationAt = Number(account?.usageInfo?.subscription?.checkedAt);
    if (account?.usageInfo?.subscription && Number.isFinite(observationAt)
      && observationAt >= (activeSnapshotAt ?? 0) && Number.isFinite(lastUpdate) && Date.now() - lastUpdate < 60000) return;
    void refreshSingleAccount(activeAccountId, false);
  }, [activeAccountId, activeSnapshotAt, refreshSingleAccount, syncEnabled]);

  useEffect(() => {
    let lastRecovery = 0;
    const recover = async () => {
      if (Date.now() - lastRecovery < 30_000) return;
      lastRecovery = Date.now();
      await syncCurrentAccount();
      const { accounts, config } = useAccountStore.getState();
      if (!config.autoRefreshInterval) return;
      for (const account of accounts) {
        const usage = account.usageInfo;
        if (!usage || usage.status === 'error' || usage.subscription?.status === 'unavailable') {
          void refreshSingleAccount(account.id, false);
        }
      }
    };
    window.addEventListener('online', recover);
    const interval = setInterval(() => { void syncCurrentAccount(); }, 15000);
    return () => {
      window.removeEventListener('online', recover);
      clearInterval(interval);
    };
  }, [syncCurrentAccount, refreshSingleAccount]);

  return { refreshAllUsage, refreshSingleAccount, refreshingIds, isRefreshingAll };
}

export default useAutoRefresh;
