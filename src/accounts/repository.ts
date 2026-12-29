import { saveAccountAuth, deleteAccountAuth } from './vault';
import { type StoredAccount, type AppConfig, type CodexAuthConfig, type AccountsStore } from '../types';
import { invoke } from '@tauri-apps/api/core';

export const DEFAULT_CONFIG: AppConfig = {
  autoRefreshInterval: 30, // 30分钟
  codexPath: 'codex',
  closeBehavior: 'ask',
  theme: 'system',
  hasInitialized: false,
  proxyMode: 'system',
  proxyEnabled: false,
  proxyUrl: 'http://127.0.0.1:7890',
  autoRestartCodexOnSwitch: false,
  skipSwitchRestartConfirm: false,
};

const DEFAULT_STORE: AccountsStore = {
  version: '1.0.0',
  accounts: [],
  config: DEFAULT_CONFIG,
};

type LegacyStoredAccount = StoredAccount & { authConfig?: CodexAuthConfig };

export function getActiveAccountId(accounts: StoredAccount[]): string | null {
  return accounts.find((account) => account.isActive)?.id ?? null;
}

export async function saveStoreWithActiveAccount(accountId: string | null): Promise<AccountsStore> {
  const latestStore = await loadAccountsStore();
  const flagsMatch = latestStore.accounts.every(account => account.isActive === (account.id === accountId));
  if (flagsMatch) return latestStore;
  await invoke('set_active_account', { accountId });
  return loadAccountsStore();
}

/**
 * 加载账号存储数据
 */
export async function loadAccountsStore(): Promise<AccountsStore> {
  try {
    const data = await invoke<string>('load_accounts_store');
    const store = JSON.parse(data) as AccountsStore & { accounts?: LegacyStoredAccount[] };
    const accounts = store.accounts ?? [];
    let needsSave = false;

    const normalizedAccounts: StoredAccount[] = [];

    for (const account of accounts) {
      if (account.authConfig) {
        await saveAccountAuth(account.id, account.authConfig);
        needsSave = true;
      }
      const normalizedAccount = { ...account } as StoredAccount & { authConfig?: CodexAuthConfig };
      delete normalizedAccount.authConfig;
      normalizedAccounts.push(normalizedAccount);
    }

    const normalizedStore: AccountsStore = {
      ...DEFAULT_STORE,
      ...store,
      accounts: normalizedAccounts,
      config: {
        ...DEFAULT_CONFIG,
        ...store.config,
        // v0.2.0 only had a switch for a fixed URL. Never discard an existing manual proxy.
        proxyMode: store.config?.proxyMode ?? (store.config?.proxyEnabled ? 'manual' : 'system'),
        proxyUrl: store.config?.proxyUrl ?? DEFAULT_CONFIG.proxyUrl,
      },
    };

    if (needsSave) {
      await saveAccountsStore(normalizedStore);
    }

    return normalizedStore;
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    if (message.includes('Store file not found')) {
      console.log('No existing store found, using default:', error);
      return DEFAULT_STORE;
    }
    throw error;
  }
}

/**
 * 保存账号存储数据
 */
export async function saveAccountsStore(store: AccountsStore): Promise<void> {
  const data = JSON.stringify(store, null, 2);
  await invoke('save_accounts_store', { data });
}

/**
 * 删除账号
 */
export async function removeAccount(accountId: string): Promise<void> {
  const store = await loadAccountsStore();
  const removedAccount = store.accounts.find((acc) => acc.id === accountId);
  store.accounts = store.accounts.filter((acc) => acc.id !== accountId);

  if (
    removedAccount?.isActive &&
    store.accounts.length > 0 &&
    !store.accounts.some((account) => account.isActive)
  ) {
    store.accounts[0] = {
      ...store.accounts[0],
      isActive: true,
    };
  }

  await saveAccountsStore(store);
  await deleteAccountAuth(accountId);
}

/**
 * 更新账号用量信息
 */
export async function updateAccountUsage(
  accountId: string,
  usageInfo: StoredAccount['usageInfo']
): Promise<void> {
  if (usageInfo) await invoke('update_account_usage', { accountId, usageInfo });
}

/**
 * 设置活动账号
 */
export async function setActiveAccount(accountId: string): Promise<void> {
  await saveStoreWithActiveAccount(accountId);
}

/**
 * 获取活动账号
 */
export async function getActiveAccount(): Promise<StoredAccount | null> {
  const store = await loadAccountsStore();
  return store.accounts.find((acc) => acc.isActive) || null;
}

/**
 * 更新应用配置
 */
export async function updateAppConfig(config: Partial<AppConfig>): Promise<void> {
  const store = await loadAccountsStore();
  store.config = { ...store.config, ...config };
  await saveAccountsStore(store);
}
