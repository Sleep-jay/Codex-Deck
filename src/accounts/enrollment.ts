import { normalizeEmail, buildIdentityFromAccountInfo, buildIdentityFromAuthConfig, isIdentityInsufficient, findBestMatch, createMissingIdentityError, buildFallbackAccountInfo } from './identity';
import { saveAccountAuth, loadAccountAuth, deleteAccountAuth } from './vault';
import { mergeLoginAccountInfo, mergeWorkspaceMetadata, fetchWorkspaceMetadata } from './metadata';
import { loadAccountsStore, saveAccountsStore } from './repository';
import { type StoredAccount, type AppConfig, type AccountInfo, type CodexAuthConfig, type AccountsStore } from '../types';
import { parseAccountInfo, generateId } from '../utils/jwt';

export type AddAccountOptions = {
  allowMissingIdentity?: boolean;
};

/**
 * 添加新账号
 */
export async function addAccount(
  authConfig: CodexAuthConfig,
  alias?: string,
  options: AddAccountOptions = {}
): Promise<StoredAccount> {
  const store = await loadAccountsStore();

  let accountInfo: AccountInfo;
  try {
    accountInfo = parseAccountInfo(authConfig);
  } catch {
    const identity = buildIdentityFromAuthConfig(authConfig);
    if (!options.allowMissingIdentity) {
      throw createMissingIdentityError();
    }
    accountInfo = buildFallbackAccountInfo(identity);
  }

  const newIdentity = buildIdentityFromAccountInfo(accountInfo);
  if (isIdentityInsufficient(newIdentity) && !options.allowMissingIdentity) {
    throw createMissingIdentityError();
  }

  // 检查是否已存在
  const match = findBestMatch(store.accounts, newIdentity);
  const existingIndex = match.rank >= 2 ? match.index : -1;

  const now = new Date().toISOString();

  if (existingIndex >= 0) {
    const existingAccount = store.accounts[existingIndex];
    await saveAccountAuth(existingAccount.id, authConfig);
    const workspaceMetadata = await fetchWorkspaceMetadata(existingAccount.id, store.config);
    const latestStore = await loadAccountsStore();
    const latestIndex = latestStore.accounts.findIndex((account) => account.id === existingAccount.id);

    if (latestIndex >= 0) {
      const latestAccount = latestStore.accounts[latestIndex];
      const nextAccount: StoredAccount = {
        ...latestAccount,
        accountInfo: mergeWorkspaceMetadata(
          mergeLoginAccountInfo(latestAccount.accountInfo, accountInfo),
          workspaceMetadata
        ),
        alias: alias || latestAccount.alias,
        updatedAt: now,
      };
      latestStore.accounts[latestIndex] = nextAccount;
      await saveAccountsStore(latestStore);
      return nextAccount;
    }

    const restoredAccount: StoredAccount = {
      ...existingAccount,
      accountInfo: mergeWorkspaceMetadata(
        mergeLoginAccountInfo(existingAccount.accountInfo, accountInfo),
        workspaceMetadata
      ),
      alias: alias || existingAccount.alias,
      updatedAt: now,
    };
    latestStore.accounts.push(restoredAccount);
    await saveAccountsStore(latestStore);
    return restoredAccount;
  }

  // ?????
  // ???????????????????????
  let autoAlias = alias || accountInfo.email.split('@')[0];
  if (!alias) {
    const newEmail = normalizeEmail(accountInfo.email);
    const hasSameEmail = newEmail && store.accounts.some(
      (acc) => normalizeEmail(acc.accountInfo.email) === newEmail
    );
    if (hasSameEmail) {
      const planLabel = accountInfo.planType.charAt(0).toUpperCase() + accountInfo.planType.slice(1);
      autoAlias = `${autoAlias} (${planLabel})`;
    }
  }

  const newAccount: StoredAccount = {
    id: generateId(),
    alias: autoAlias,
    accountInfo,
    isActive: store.accounts.length === 0, // ?????????
    createdAt: now,
    updatedAt: now,
  };

  await saveAccountAuth(newAccount.id, authConfig);
  const workspaceMetadata = await fetchWorkspaceMetadata(newAccount.id, store.config);
  const latestStore = await loadAccountsStore();
  const latestMatch = findBestMatch(latestStore.accounts, newIdentity);

  if (latestMatch.rank >= 2 && latestMatch.index >= 0) {
    const latestAccount = latestStore.accounts[latestMatch.index];
    await saveAccountAuth(latestAccount.id, authConfig);
    if (latestAccount.id !== newAccount.id) {
      await deleteAccountAuth(newAccount.id).catch((error) => {
        console.log(`Failed to delete temporary auth for account ${newAccount.id}:`, error);
      });
    }

    const nextAccount: StoredAccount = {
      ...latestAccount,
      accountInfo: mergeWorkspaceMetadata(
        mergeLoginAccountInfo(latestAccount.accountInfo, accountInfo),
        workspaceMetadata
      ),
      alias: alias || latestAccount.alias,
      updatedAt: now,
    };
    latestStore.accounts[latestMatch.index] = nextAccount;
    await saveAccountsStore(latestStore);
    return nextAccount;
  }

  const finalAccount: StoredAccount = {
    ...newAccount,
    accountInfo: mergeWorkspaceMetadata(newAccount.accountInfo, workspaceMetadata),
    isActive: latestStore.accounts.length === 0,
  };
  latestStore.accounts.push(finalAccount);
  await saveAccountsStore(latestStore);

  return finalAccount;
}

export async function refreshAccountsWorkspaceMetadata(config: AppConfig): Promise<StoredAccount[]> {
  const store = await loadAccountsStore();
  const accountInfoUpdates = new Map<string, AccountInfo>();

  await Promise.all(
    store.accounts.map(async (account) => {
      let baseAccountInfo = account.accountInfo;
      try {
        const authConfig = await loadAccountAuth(account.id);
        const parsedAccountInfo = parseAccountInfo(authConfig);
        baseAccountInfo = {
          ...mergeLoginAccountInfo(account.accountInfo, parsedAccountInfo),
          accountStructure: account.accountInfo.accountStructure,
          workspaceName: account.accountInfo.workspaceName,
        };
      } catch (error) {
        console.log(`Failed to reload account info from auth for account ${account.id}:`, error);
      }

      const metadata = await fetchWorkspaceMetadata(account.id, config);
      const accountInfo = mergeWorkspaceMetadata(baseAccountInfo, metadata);

      if (JSON.stringify(accountInfo) !== JSON.stringify(account.accountInfo)) {
        accountInfoUpdates.set(account.id, accountInfo);
      }
    })
  );

  if (accountInfoUpdates.size === 0) {
    return store.accounts;
  }

  const latestStore = await loadAccountsStore();
  let changed = false;
  const updatedAccounts = latestStore.accounts.map((account) => {
    const nextAccountInfo = accountInfoUpdates.get(account.id);
    if (!nextAccountInfo) {
      return account;
    }

    if (JSON.stringify(nextAccountInfo) === JSON.stringify(account.accountInfo)) {
      return account;
    }

    changed = true;
    return {
      ...account,
      accountInfo: nextAccountInfo,
    };
  });

  if (!changed) {
    return latestStore.accounts;
  }

  const nextStore: AccountsStore = {
    ...latestStore,
    accounts: updatedAccounts,
  };
  await saveAccountsStore(nextStore);
  return nextStore.accounts;
}
