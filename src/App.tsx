import { useLogin } from './accounts/useLogin';
import { t } from './i18n';
import { useCallback, useEffect, useEffectEvent, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useDesktop } from './shell/useDesktop';
import { open, save } from '@tauri-apps/plugin-dialog';
import {
  AddAccountModal,
  CloseBehaviorDialog,
  ConfirmDialog,
  EmptyState,
  Header,
  QuickLoginModal,
  SettingsModal,
  StatsSummary,
  SwitchRestartDialog,
  Toast,
} from './components';
import { useAutoRefresh } from './hooks';
import { useProxyStatus } from './hooks/useProxyStatus';
import { Icon } from './components/Icon';
import { accountNeedsLogin } from './utils/accountCatalog';
import { useAccountStore } from './stores/useAccountStore';
import type { StoredAccount } from './types';
import { Catalog } from './catalog/Catalog';
import { syncCodexProxyEnv } from './utils/codexEnv';
import { reconcileLoginReferences } from './accounts/vault';
import { exportAccountsBackup, importAccountsBackup } from './accounts/backup';
import { isMissingIdentityError } from './accounts/identity';
import { type AddAccountOptions } from './accounts/enrollment';

type TrayAccountSwitchedPayload = {
  accountId?: string;
};

function App() {
  const {
    accounts,
    config,
    isLoading,
    error,
    loadAccounts,
    addAccount,
    removeAccount,
    switchToAccount,
    syncCurrentAccount,
    updateConfig,
    setError,
    clearError,
  } = useAccountStore();
  const { refreshAllUsage, refreshSingleAccount, refreshingIds, isRefreshingAll } = useAutoRefresh();

  useEffect(() => {
    const system = window.matchMedia('(prefers-color-scheme: dark)');
    const apply = () => {
      const dark = config.theme === 'dark' || (config.theme !== 'light' && system.matches);
      document.documentElement.dataset.theme = dark ? 'dark' : 'light';
    };
    apply();
    system.addEventListener('change', apply);
    return () => system.removeEventListener('change', apply);
  }, [config.theme]);

  const [showAddModal, setShowAddModal] = useState(false);
  const [showSettings, setShowSettings] = useState(false);
  const [showCloseBehaviorDialog, setShowCloseBehaviorDialog] = useState(false);
  const [isInitializing, setIsInitializing] = useState(false);
  const [shouldInitialRefresh, setShouldInitialRefresh] = useState(false);
  const [hasLoadedAccounts, setHasLoadedAccounts] = useState(false);
  const [toast, setToast] = useState<{ message: string; tone: 'success' | 'warning' } | null>(null);
  const autoImportInFlightRef = useRef(false);
  const toastTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [deleteConfirm, setDeleteConfirm] = useState<{
    isOpen: boolean;
    accountId: string | null;
    accountName: string;
  }>({
    isOpen: false,
    accountId: null,
    accountName: '',
  });
  const [identityConfirm, setIdentityConfirm] = useState<{
    isOpen: boolean;
    authJson: string;
    alias?: string;
    source: 'manual' | 'sync' | 'auto' | 'quick-login';
  } | null>(null);
  const [isSyncingCodexProxyEnv, setIsSyncingCodexProxyEnv] = useState(false);
  const [pendingSwitch, setPendingSwitch] = useState<StoredAccount | null>(null);
  const [switchingAccountId, setSwitchingAccountId] = useState<string | null>(null);
  const switching = switchingAccountId !== null;
  const switchLock = useRef(false);
  const [switchWarning, setSwitchWarning] = useState('');
  const [syncPrompt, setSyncPrompt] = useState(false);
  const [configBusy, setConfigBusy] = useState(false);
  const network = useProxyStatus(config, hasLoadedAccounts);
  const controlsDisabled = isLoading || !hasLoadedAccounts;
  const showToast = useCallback((message: string, tone: 'success' | 'warning' = 'success') => {
    if (toastTimerRef.current) {
      clearTimeout(toastTimerRef.current);
    }
    setToast({ message, tone });
    toastTimerRef.current = setTimeout(() => {
      setToast(null);
    }, tone === 'warning' ? 5200 : 2600);
  }, []);

  useEffect(() => {
    let active = true;

    const runLoad = async () => {
      await loadAccounts();
      if (active) {
        setHasLoadedAccounts(true);
        await syncCurrentAccount();
        if (active && await reconcileLoginReferences(useAccountStore.getState().accounts)) {
          await loadAccounts();
        }
      }
    };

    void runLoad();

    return () => {
      active = false;
    };
  }, [loadAccounts, syncCurrentAccount]);

  useEffect(() => {
    if (!hasLoadedAccounts) return;

    let cancelled = false;

    const finishInitializing = () => {
      if (!cancelled) {
        setIsInitializing(false);
      }
    };

    const run = async () => {
      if (accounts.length > 0) {
        if (!config.hasInitialized) {
          await updateConfig({ hasInitialized: true });
        }
        finishInitializing();
        return;
      }

      if (config.hasInitialized || autoImportInFlightRef.current) {
        finishInitializing();
        return;
      }

      autoImportInFlightRef.current = true;
      if (!cancelled) {
        setIsInitializing(true);
      }

      let authJson: string | null = null;
      try {
        authJson = await invoke<string>('read_codex_auth');
        await addAccount(authJson);
        if (!cancelled) {
          setShouldInitialRefresh(true);
        }
      } catch (currentError) {
        if (authJson && isMissingIdentityError(currentError) && !cancelled) {
          setIdentityConfirm({ isOpen: true, authJson, source: 'auto' });
          clearError();
        }
      } finally {
        try {
          await updateConfig({ hasInitialized: true });
        } catch (updateConfigError) {
          console.warn(t('标记应用已初始化失败:'), updateConfigError);
        }
        autoImportInFlightRef.current = false;
        finishInitializing();
      }
    };

    void run();

    return () => {
      cancelled = true;
    };
  }, [accounts.length, addAccount, clearError, config.hasInitialized, hasLoadedAccounts, updateConfig]);

  useEffect(() => {
    if (!shouldInitialRefresh || accounts.length === 0) return;

    let cancelled = false;

    const runInitialRefresh = async () => {
      const targetId = accounts.find((account) => account.isActive)?.id ?? accounts[0].id;
      try {
        const result = await refreshSingleAccount(targetId);
        if (!cancelled && result.status !== 'skipped') {
          setShouldInitialRefresh(false);
        }
      } catch {
        if (!cancelled) {
          setShouldInitialRefresh(false);
        }
      }
    };

    void runInitialRefresh();

    return () => {
      cancelled = true;
    };
  }, [accounts, refreshSingleAccount, shouldInitialRefresh]);

  useEffect(() => {
    if (!error) return;
    const timer = setTimeout(clearError, 5000);
    return () => clearTimeout(timer);
  }, [error, clearError]);

  useEffect(() => {
    return () => {
      if (toastTimerRef.current) {
        clearTimeout(toastTimerRef.current);
      }
    };
  }, []);

  const handleApplyCloseBehavior = useDesktop(hasLoadedAccounts, switchLock, setShowCloseBehaviorDialog);

  const handleAddAccount = async (authJson: string, alias?: string) => {
    try {
      await addAccount(authJson, alias);
    } catch (currentError) {
      if (isMissingIdentityError(currentError)) {
        setIdentityConfirm({ isOpen: true, authJson, alias, source: 'manual' });
        clearError();
        return;
      }
      throw currentError;
    }
  };

  const { quickLoginState, handleCloseQuickLogin, handleQuickLogin } = useLogin(
    authJson => setIdentityConfirm({ isOpen: true, authJson, source: 'quick-login' }),
    () => setShouldInitialRefresh(true),
    showToast,
  );

  const syncCurrentCodexAccount = async (): Promise<boolean> => {
    try {
      const previousAccountIds = new Set(
        useAccountStore.getState().accounts.map((account) => account.id)
      );
      const authJson = await invoke<string>('read_codex_auth');
      try {
        await addAccount(authJson);
      } catch (currentError) {
        if (isMissingIdentityError(currentError)) {
          setIdentityConfirm({ isOpen: true, authJson, source: 'sync' });
          clearError();
          return false;
        }
        throw currentError;
      }

      const nextAccounts = useAccountStore.getState().accounts;
      const addedNewAccount = nextAccounts.some((account) => !previousAccountIds.has(account.id));

      await syncCurrentAccount();
      setShouldInitialRefresh(true);
      if (addedNewAccount) {
        showToast(t('已导入并同步当前登录账号'), 'success');
      }
      return true;
    } catch {
      setError(t('未找到当前 Codex 配置文件，请先完成 Codex 登录。'));
      return false;
    }
  };

  const handleSyncAccount = async () => {
    await syncCurrentCodexAccount();
  };

  const handleImportBackup = async () => {
    try {
      const selected = await open({
        multiple: false,
        filters: [
          {
            name: t('Codex Deck 账号备份'),
            extensions: ['json'],
          },
        ],
      });

      if (!selected || Array.isArray(selected)) return;

      const backupJson = await invoke<string>('read_file_content', {
        filePath: selected,
      });
      const result = await importAccountsBackup(backupJson);
      await loadAccounts();
      showToast(t("已导入 {0} 个账号", result.importedCount), 'success');
    } catch (currentError) {
      setError(currentError instanceof Error ? currentError.message : t('导入备份失败'));
    }
  };

  const handleExportBackup = async () => {
    try {
      const filePath = await save({
        defaultPath: `codex-deck-backup-${new Date().toISOString().slice(0, 10)}.json`,
        filters: [
          {
            name: t('Codex Deck 账号备份'),
            extensions: ['json'],
          },
        ],
      });

      if (!filePath) return;

      const backupJson = await exportAccountsBackup();
      await invoke('write_file_content', {
        filePath,
        content: backupJson,
      });
      showToast(t('备份已导出'), 'success');
    } catch (currentError) {
      setError(currentError instanceof Error ? currentError.message : t('导出备份失败'));
    }
  };

  const handleConfirmIdentityImport = async () => {
    if (!identityConfirm) return;
    const { authJson, alias, source } = identityConfirm;
    setIdentityConfirm(null);

    const options: AddAccountOptions = { allowMissingIdentity: true };
    try {
      await addAccount(authJson, alias, options);
      if (source !== 'manual') {
        await syncCurrentAccount();
        setShouldInitialRefresh(true);
      }
    } catch (currentError) {
      setError(currentError instanceof Error ? currentError.message : t('导入失败'));
    }
  };

  const handleRefreshAll = async () => {
    const result = await refreshAllUsage();
    if (result.skipped) return;
    if (result.missing === 0 && result.updated > 0) {
      showToast(t('用量已更新'));
    } else if (result.updated > 0) {
      showToast(t('已更新 ') + result.updated + t(' 个账号；') + result.missing + t(' 个未更新'), 'warning');
    } else if (result.missing > 0) {
      showToast(t('未能获取最新用量，已保留可用的上次数据。'), 'warning');
    }
  };

  const handleRefresh = async (accountId: string) => {
    if (refreshingIds.has(accountId)) return;
    const result = await refreshSingleAccount(accountId);
    if (result.status === 'success') {
      showToast(t('用量已更新'));
    } else if (result.status !== 'skipped') {
      showToast(result.message || t('暂未取得最新用量，请稍后重试。'), 'warning');
    }
  };

  const handleSyncCodexProxyEnv = async () => {
    if (isSyncingCodexProxyEnv) return;

    setIsSyncingCodexProxyEnv(true);
    try {
      const result = await syncCodexProxyEnv(config);

      if (result.mode === 'written') {
        showToast(t('已将代理写入 Codex 环境文件'), 'success');
      } else {
        showToast(t('已清理 Codex 环境文件中的代理变量'), 'success');
      }
    } catch (currentError) {
      setError(currentError instanceof Error ? currentError.message : t('同步 Codex 代理配置失败'));
    } finally {
      setIsSyncingCodexProxyEnv(false);
    }
  };

  const completeAccountSwitch = async (account: StoredAccount, restart: boolean, remember = false) => {
    if (switchLock.current) return;
    switchLock.current = true;
    setPendingSwitch(null);
    setSwitchingAccountId(account.id);
    setSwitchWarning('');
    setToast(null);
    try {
      const result = await switchToAccount(account.id, restart);
      if (result.warning) setSwitchWarning(result.warning);
      else if (restart && !result.appRestarted) setSwitchWarning(t('账号已切换，未确认桌面端是否打开。'));
      else showToast(restart ? t('账号已切换，Codex 桌面端已打开') : t('账号已切换。已打开的桌面端需重新启动才能生效。'));
      if (remember && result.appRestarted && !result.warning) {
        try { await updateConfig({ skipSwitchRestartConfirm: true }); }
        catch { showToast(t('未能保存自动重启偏好，下次切换仍会询问。'), 'warning'); }
      }
    } catch (failure) {
      const message = failure instanceof Error ? failure.message : String(failure || t('切换失败，请重试。'));
      clearError();
      setSwitchWarning(message);
    } finally {
      setSwitchingAccountId(null);
      switchLock.current = false;
    }
  };

  const handleToggleAutoRestartCodex = async () => {
    if (controlsDisabled || configBusy) return;
    setConfigBusy(true);
    try {
      await updateConfig({ autoRestartCodexOnSwitch: !config.autoRestartCodexOnSwitch, skipSwitchRestartConfirm: false });
      showToast(config.autoRestartCodexOnSwitch ? t('已关闭自动重启') : t('切号后将关闭并重新打开桌面端，首次操作前会询问。'));
    } catch {
      showToast(t('未能保存重启设置，请重试。'), 'warning');
    } finally {
      setConfigBusy(false);
    }
  };

  const handleSwitchAccount = async (account: StoredAccount) => {
    if (switchLock.current || isLoading || account.isActive) return;
    // A previously rejected usage request may predate the latest login.
    if (account.usageInfo?.status === 'stale_token' || account.usageInfo?.status === 'expired') {
      switchLock.current = true;
      setSwitchingAccountId(account.id);
      try {
        const check = await refreshSingleAccount(account.id);
        const latest = useAccountStore.getState().accounts.find(item => item.id === account.id);
        if (!latest || latest.isActive) return;
        if (check.status === 'error' || check.status === 'skipped') {
          showToast(check.message || t('暂未取得最新用量，请稍后重试。'), 'warning');
          return;
        }
        account = latest;
      } finally {
        setSwitchingAccountId(null);
        switchLock.current = false;
      }
    }
    if (accountNeedsLogin(account)) {
      await handleQuickLogin(account.alias || account.accountInfo.email);
      return;
    }
    if (config.autoRestartCodexOnSwitch && !config.skipSwitchRestartConfirm) {
      setPendingSwitch(account);
      return;
    }
    await completeAccountSwitch(account, config.autoRestartCodexOnSwitch);
  };

  const trayRequest = useEffectEvent((payload: TrayAccountSwitchedPayload) => {
    // Showing the main window can start a focus reload; don't discard a valid tray request.
    if (!hasLoadedAccounts || switchLock.current || configBusy || pendingSwitch || showSettings || showCloseBehaviorDialog ||
        showAddModal || quickLoginState || identityConfirm || deleteConfirm.isOpen || syncPrompt) {
      showToast(t('有操作正在进行，请完成后再切换。'), 'warning');
      return;
    }
    const account = accounts.find(a => a.id === payload.accountId);
    if (!account) showToast(t('账号不存在，请刷新后再试。'), 'warning');
    else void handleSwitchAccount(account);
  });

  useEffect(() => {
    let disposed = false;
    const registration = listen<TrayAccountSwitchedPayload>('tray-account-switch-requested', event => {
      if (!disposed) trayRequest(event.payload);
    });
    return () => {
      disposed = true;
      void registration.then(unlisten => unlisten());
    };
  }, []);

  return (
    <>
      <div className="deck-shell paper-shell">
        <Header
          accountCount={accounts.length}
          mastStatus={hasLoadedAccounts && <StatsSummary config={config} network={network}
            disabled={controlsDisabled} busy={configBusy} onSettings={() => setShowSettings(true)}
            onToggleRestart={handleToggleAutoRestartCodex}/>}
          onAddAccount={() => setShowAddModal(true)}
          onQuickLogin={() => void handleQuickLogin()}
          onReadCurrentAccount={handleSyncAccount}
          onImportBackup={handleImportBackup}
          onExportBackup={handleExportBackup}
          onRefreshAll={handleRefreshAll}
          onSyncCodexProxyEnv={() => setSyncPrompt(true)}
          onOpenSettings={() => setShowSettings(true)}
          isRefreshingAll={isRefreshingAll}
          isSyncingCodexProxyEnv={isSyncingCodexProxyEnv}
          isLoading={controlsDisabled}
        />
        <main className="frame catalog-main">
          {switching && <div className="deck-banner" role="status"><Icon name="refresh" spin/>
            {config.autoRestartCodexOnSwitch ? t('正在切换账号并启动 Codex 桌面端…') : t('正在切换账号…')}</div>}
          {switchWarning && <div className="deck-banner deck-caution" role="alert"><Icon name="alert" />
            <span>{switchWarning}</span><button className="deck-mini" onClick={() => setSwitchWarning('')} aria-label={t("关闭提示")}><Icon name="close"/></button>
          </div>}
          {error && (
            <div className="mb-4 p-3 bg-red-50 border border-red-200 rounded-xl text-red-600 text-sm flex items-center justify-between animate-fade-in">
              <div className="flex items-center gap-2">
                <svg className="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                  <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={2} d="M12 8v4m0 4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z" />
                </svg>
                <span>{error}</span>
              </div>
              <button onClick={clearError} className="text-red-500 hover:text-red-600 p-1">
                <svg className="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                  <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={2} d="M6 18L18 6M6 6l12 12" />
                </svg>
              </button>
            </div>
          )}

          {isInitializing && accounts.length === 0 && (
            <div className="flex items-center justify-center py-20">
              <div className="flex items-center gap-2 text-[var(--dash-text-secondary)]">
                <svg className="w-5 h-5 animate-spin" fill="none" viewBox="0 0 24 24">
                  <circle className="opacity-25" cx="12" cy="12" r="10" stroke="currentColor" strokeWidth="4" />
                  <path className="opacity-75" fill="currentColor" d="M4 12a8 8 0 018-8V0C5.373 0 0 5.373 0 12h4zm2 5.291A7.962 7.962 0 014 12H0c0 3.042 1.135 5.824 3 7.938l3-2.647z" />
                </svg>
                <span className="text-sm">{t("初始化中...")}</span>
              </div>
            </div>
          )}

          {isLoading && accounts.length === 0 && !isInitializing && (
            <div className="flex items-center justify-center py-20">
              <div className="flex items-center gap-2 text-[var(--dash-text-secondary)]">
                <svg className="w-5 h-5 animate-spin" fill="none" viewBox="0 0 24 24">
                  <circle className="opacity-25" cx="12" cy="12" r="10" stroke="currentColor" strokeWidth="4" />
                  <path className="opacity-75" fill="currentColor" d="M4 12a8 8 0 018-8V0C5.373 0 0 5.373 0 12h4zm2 5.291A7.962 7.962 0 014 12H0c0 3.042 1.135 5.824 3 7.938l3-2.647z" />
                </svg>
                <span className="text-sm">{t("加载中...")}</span>
              </div>
            </div>
          )}

          {hasLoadedAccounts && !isLoading && !isInitializing && accounts.length === 0 && (
            <EmptyState onAddAccount={() => void handleQuickLogin()} />
          )}

          {accounts.length > 0 && (
            <Catalog accounts={accounts} controlsDisabled={controlsDisabled}
              switchingAccountId={switchingAccountId} refreshingIds={refreshingIds}
              handleRefresh={handleRefresh} handleSwitchAccount={handleSwitchAccount}
              onDelete={account => setDeleteConfirm({
                isOpen: true, accountId: account.id, accountName: account.alias || account.accountInfo.email,
              })}/>
          )}
          <footer className="catalog-foot">
            <span><Icon name="box" size={12}/>{t("本地存储")}</span>
            <span><Icon name="clock" size={12}/>{config.autoRefreshInterval > 0
              ? t('跟随 Codex 同步 · 其他账号每 ') + config.autoRefreshInterval + t(' 分钟更新')
              : t('自动同步已关闭')}</span>
          </footer>
        </main>
      </div>

      {showAddModal && <AddAccountModal
        isOpen
        onClose={() => setShowAddModal(false)}
        onAdd={handleAddAccount}
      />}

      <QuickLoginModal
        isOpen={!!quickLoginState?.isOpen}
        phase={quickLoginState?.phase || 'starting'}
        title={quickLoginState?.title || t('快速登录并导入')}
        message={quickLoginState?.message || ''}
        detail={quickLoginState?.detail}
        canClose={quickLoginState?.canClose}
        canCancel={quickLoginState?.canCancel}
        onClose={() => {
          void handleCloseQuickLogin();
        }}
        onCancel={() => {
          void handleCloseQuickLogin();
        }}
      />

      {showCloseBehaviorDialog && (
        <CloseBehaviorDialog
          isOpen={showCloseBehaviorDialog}
          defaultBehavior={config.closeBehavior}
          onClose={() => setShowCloseBehaviorDialog(false)}
          onConfirm={(behavior, remember) => {
            void handleApplyCloseBehavior(behavior, remember);
          }}
        />
      )}

      <SettingsModal
        isOpen={showSettings}
        config={config}
        network={network}
        onClose={() => setShowSettings(false)}
        onSave={async values => {
          await updateConfig(values);
          showToast(t('设置已保存'));
        }}
      />

      {pendingSwitch && <SwitchRestartDialog
        accountName={pendingSwitch.alias || pendingSwitch.accountInfo.email}
        onClose={() => setPendingSwitch(null)}
        onConfirm={remember => { void completeAccountSwitch(pendingSwitch, true, remember); }}
      />}

      <ConfirmDialog isOpen={syncPrompt} title={t("同步代理到 Codex？")} variant="info"
        message={config.proxyMode === 'manual'
          ? t('将覆盖 Codex 的 .env 中的固定代理变量。不会修改 Windows 网络设置。')
          : t('将清除 Codex 的 .env 中的固定代理变量，不会复制当前系统代理地址或修改 Windows 设置。')}
        confirmText={t("同步")} onConfirm={() => { setSyncPrompt(false); void handleSyncCodexProxyEnv(); }}
        onCancel={() => setSyncPrompt(false)} />

      <ConfirmDialog
        isOpen={deleteConfirm.isOpen}
        title={t("删除账号")}
        message={t("确定要删除账号 “{0}” 吗？此操作无法撤销。", deleteConfirm.accountName)}
        confirmText={t("删除")}
        cancelText={t("取消")}
        variant="danger"
        onConfirm={async () => {
          if (deleteConfirm.accountId) {
            await removeAccount(deleteConfirm.accountId);
          }
          setDeleteConfirm({ isOpen: false, accountId: null, accountName: '' });
        }}
        onCancel={() => setDeleteConfirm({ isOpen: false, accountId: null, accountName: '' })}
      />

      <ConfirmDialog
        isOpen={!!identityConfirm?.isOpen}
        title={t("账号身份信息缺失")}
        message={t("未检测到有效的账号邮箱或用户 ID。继续导入可能导致账号无法区分，建议确认后再决定是否导入。")}
        confirmText={t("继续导入")}
        cancelText={t("取消")}
        variant="warning"
        onConfirm={handleConfirmIdentityImport}
        onCancel={() => setIdentityConfirm(null)}
      />

      {toast && (
        <div className="fixed bottom-10 left-1/2 -translate-x-1/2 z-50 pointer-events-none">
          <Toast message={toast.message} tone={toast.tone} />
        </div>
      )}

    </>
  );
}

export default App;
