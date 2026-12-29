import { DEFAULT_CONFIG } from '../accounts/repository';
import { t } from '../i18n';
import { invoke } from '@tauri-apps/api/core';
import { create } from 'zustand';
import type { StoredAccount, AccountsStore, AppConfig, UsageInfo, CodexAuthConfig } from '../types';
import { loadAccountsStore, saveAccountsStore, removeAccount as removeAccountFromStore } from '../accounts/repository';
import { addAccount as addAccountToStore, type AddAccountOptions } from '../accounts/enrollment';
import { syncCurrentAccount as syncCurrent, switchToAccount as switchAccount, type SwitchResult } from '../accounts/current';
import { isMissingIdentityError } from '../accounts/identity';

interface AccountState {
  accounts: StoredAccount[];
  activeAccountId: string | null;
  config: AppConfig;
  isLoading: boolean;
  error: string | null;

  loadAccounts: () => Promise<void>;
  syncCurrentAccount: () => Promise<void>;
  addAccount: (authJson: string, alias?: string, options?: AddAccountOptions) => Promise<void>;
  removeAccount: (accountId: string) => Promise<void>;
  switchToAccount: (accountId: string, restartDesktop?: boolean) => Promise<SwitchResult>;
  updateUsage: (accountId: string, usage: UsageInfo) => Promise<void>;
  updateConfig: (config: Partial<AppConfig>) => Promise<void>;
  setError: (message: string) => void;
  clearError: () => void;
}

function buildStateFromStore(store: AccountsStore) {
  const activeAccount = store.accounts.find((account) => account.isActive);
  return {
    accounts: store.accounts,
    activeAccountId: activeAccount?.id ?? null,
    config: { ...DEFAULT_CONFIG, ...store.config },
  };
}

// Serialize short local mutations. Network fetching never joins this queue.
let mutationTail: Promise<unknown> = Promise.resolve();
function mutate<T>(fn: () => Promise<T>): Promise<T> {
  const result = mutationTail.then(fn);
  mutationTail = result.catch(() => undefined);
  return result;
}
// Identity changes and the optional Codex restart are independent of quota patches.
let identityTail: Promise<unknown> = Promise.resolve();
function changeIdentity<T>(fn: () => Promise<T>): Promise<T> {
  const result = identityTail.then(fn);
  identityTail = result.catch(() => undefined);
  return result;
}
let syncInFlight: Promise<void> | undefined;
let latestLoadRequestId = 0;

function invalidatePendingLoads(): void {
  latestLoadRequestId += 1;
}

export const useAccountStore = create<AccountState>((set, get) => ({
  accounts: [],
  activeAccountId: null,
  config: DEFAULT_CONFIG,
  isLoading: false,
  error: null,

  loadAccounts: async () => {
    const requestId = ++latestLoadRequestId;
    if (get().accounts.length === 0) set({ isLoading: true });

    try {
      const finalStore = await loadAccountsStore();

      if (requestId !== latestLoadRequestId) {
        return;
      }

      set({
        ...buildStateFromStore(finalStore),
        isLoading: false,
        error: null,
      });
    } catch (error) {
      if (requestId !== latestLoadRequestId) {
        return;
      }

      set({
        isLoading: false,
        error: error instanceof Error ? error.message : 'Failed to load accounts',
      });
    }
  },

  syncCurrentAccount: () => {
    if (syncInFlight) return syncInFlight;
    syncInFlight = changeIdentity(async () => {
      invalidatePendingLoads();
      await syncCurrent();
      await mutate(async () => {
        const store = await loadAccountsStore();
        set(buildStateFromStore(store));
      });
    }).catch((error: unknown) => {
      console.warn('Failed to sync current account:', error);
    }).finally(() => {
      syncInFlight = undefined;
    });
    return syncInFlight;
  },

  addAccount: async (authJson: string, alias?: string, options?: AddAccountOptions) => mutate(async () => {
    invalidatePendingLoads();
    set({ isLoading: true, error: null });
    try {
      const authConfig = JSON.parse(authJson) as CodexAuthConfig;
      await addAccountToStore(authConfig, alias, options);
      const store = await loadAccountsStore();
      set({
        ...buildStateFromStore(store),
        isLoading: false,
        error: null,
      });
    } catch (error) {
      if (isMissingIdentityError(error)) {
        set({ isLoading: false, error: null });
        throw error;
      }

      set({
        isLoading: false,
        error: error instanceof Error ? error.message : 'Failed to add account',
      });
      throw error;
    }
  }),

  removeAccount: async (accountId: string) => mutate(async () => {
    invalidatePendingLoads();
    set({ isLoading: true, error: null });
    try {
      await removeAccountFromStore(accountId);
      const store = await loadAccountsStore();
      set({
        ...buildStateFromStore(store),
        isLoading: false,
        error: null,
      });
    } catch (error) {
      set({
        isLoading: false,
        error: error instanceof Error ? error.message : 'Failed to remove account',
      });
    }
  }),

  switchToAccount: async (accountId: string, restartDesktop = false) => changeIdentity(async () => {
    invalidatePendingLoads();
    set({ error: null });
    try {
      const result = await switchAccount(accountId, restartDesktop);
      set((state) => ({
        activeAccountId: accountId,
        accounts: state.accounts.map((account) => ({
          ...account,
          isActive: account.id === accountId,
        })),
        error: null,
      }));
      return result;
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error || t('切换失败，请重试。'));
      set({ error: message });
      throw new Error(message);
    }
  }),

  updateUsage: (accountId, usage) => mutate(async () => {
    invalidatePendingLoads();
    await invoke('update_account_usage', { accountId, usageInfo: usage });
    // Read back the atomic native merge, including independent subscription freshness and
    // last confirmed plan. Do not reconstruct a different cache in the frontend.
    const store = await loadAccountsStore();
    set(buildStateFromStore(store));
  }),

  updateConfig: (config) => mutate(async () => {
    invalidatePendingLoads();
    const store = await loadAccountsStore();
    const nextStore: AccountsStore = {
      ...store,
      config: { ...store.config, ...config },
    };
    await saveAccountsStore(nextStore);
    set({ config: nextStore.config });
  }),

  setError: (message: string) => set({ error: message }),
  clearError: () => set({ error: null }),
}));
