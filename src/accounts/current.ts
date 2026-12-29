import { t } from '../i18n';
import { type AccountIdentity, buildIdentityFromAuthConfig, areAuthConfigsEquivalent, isEmptyIdentity, findBestMatch } from './identity';
import { saveAccountAuth, loadAccountAuth } from './vault';
import { setActiveAccount, getActiveAccountId, saveStoreWithActiveAccount, loadAccountsStore } from './repository';
import { type AccountInfo, type CodexAuthConfig } from '../types';
import { parseAccountInfo } from '../utils/jwt';
import { invoke } from '@tauri-apps/api/core';

/**
 * 读取当前 .codex/auth.json 的账号ID
 */
export async function getCurrentAuthAccountId(): Promise<string | null> {
  try {
    const authJson = await invoke<string>('read_codex_auth');
    const authConfig = JSON.parse(authJson) as CodexAuthConfig;

    const identity = buildIdentityFromAuthConfig(authConfig);
    return identity.accountId ?? null;
  } catch (error) {
    console.log('Failed to read current auth:', error);
    return null;
  }
}

/**
 * 同步当前登录账号状态
 * 读取 .codex/auth.json 并与系统中的账号比对，更新 isActive 状态
 * 如果 auth.json 不存在，则清除所有账号的 isActive 状态
 */
export async function syncCurrentAccount(): Promise<string | null> {
  let currentIdentity: AccountIdentity | null = null;
  let currentAuthConfig: CodexAuthConfig | null = null;
  try {
    const authJson = await invoke<string>('read_codex_auth');
    const authConfig = JSON.parse(authJson) as CodexAuthConfig;
    currentAuthConfig = authConfig;
    currentIdentity = buildIdentityFromAuthConfig(authConfig);
  } catch (error) {
    console.log('Failed to read current auth:', error);
  }

  const store = await loadAccountsStore();
  let matchedId: string | null = null;

  if (!currentIdentity || isEmptyIdentity(currentIdentity)) {
    await saveStoreWithActiveAccount(null);
    return null;
  }

  const match = findBestMatch(store.accounts, currentIdentity, 'active');
  if (match.index < 0) {
    await saveStoreWithActiveAccount(null);
    return null;
  }
  matchedId = store.accounts[match.index].id;

  const persistedStore = await saveStoreWithActiveAccount(matchedId);
  matchedId = matchedId && persistedStore.accounts.some((account) => account.id === matchedId)
    ? matchedId
    : getActiveAccountId(persistedStore.accounts);

  if (matchedId && currentAuthConfig) {
    let shouldPersistCurrentAuth = false;

    try {
      const storedAuth = await loadAccountAuth(matchedId);
      shouldPersistCurrentAuth = !areAuthConfigsEquivalent(storedAuth, currentAuthConfig);
    } catch (error) {
      console.log(`Failed to read stored auth for account ${matchedId}:`, error);
      shouldPersistCurrentAuth = true;
    }

    if (shouldPersistCurrentAuth) {
      await saveAccountAuth(matchedId, currentAuthConfig);
    }
    // Keep the existing login-reference date synchronized with Codex's own fresh login
    // snapshot. This is reference metadata only; the live plan comes from the backend.
    let reference: AccountInfo | undefined;
    try { reference = parseAccountInfo(currentAuthConfig); } catch { /* No new claim. */ }
    if (reference?.subscriptionRecordedAt && reference.accountId === currentIdentity.accountId
      && reference.userId && reference.userId === currentIdentity.userId) {
      const latest = await loadAccountsStore();
      const account = latest.accounts.find(item => item.id === matchedId);
      if (account && account.accountInfo.accountId === reference.accountId
        && account.accountInfo.userId === reference.userId
        && (account.accountInfo.subscriptionRecordedAt ?? 0) < reference.subscriptionRecordedAt) {
        await invoke('update_login_reference', {
          accountId: matchedId, workspaceId: reference.accountId, userId: reference.userId,
          recordedAt: reference.subscriptionRecordedAt,
          referencePlanType: reference.subscriptionReferencePlanType ?? null,
          activeUntil: reference.subscriptionActiveUntil ?? null,
        });
      }
    }
  }

  return matchedId;
}

export interface SwitchResult {
  appRestarted: boolean;
  cliRestarted: false;
  warning?: string;
}

/** Preserve refreshed credentials, then let one native transaction stop → switch → launch. */
export async function switchToAccount(accountId: string, restartDesktop = false): Promise<SwitchResult> {
  await syncCurrentAccount();
  const result = await invoke<SwitchResult>('switch_codex_account', { accountId, restartDesktop });
  // At this point the switch has committed, even if the window did not appear.
  try {
    await setActiveAccount(accountId);
  } catch {
    result.warning = result.warning || t('账号已切换，但本地列表未同步，请刷新确认。');
  }
  return result;
}
