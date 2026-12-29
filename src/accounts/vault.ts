import { type StoredAccount, type CodexAuthConfig } from '../types';
import { parseAccountInfo } from '../utils/jwt';
import { invoke } from '@tauri-apps/api/core';

export async function saveAccountAuth(accountId: string, authConfig: CodexAuthConfig): Promise<void> {
  await invoke('save_account_auth', {
    accountId,
    authConfig: JSON.stringify(authConfig),
  });
}

export async function loadAccountAuth(accountId: string): Promise<CodexAuthConfig> {
  const authJson = await invoke<string>('read_account_auth', { accountId });
  return JSON.parse(authJson) as CodexAuthConfig;
}

// Older imports may predate the timestamped login reference. Reconcile these
// once at startup, with the same user and workspace checks as the active login.
export async function reconcileLoginReferences(accounts: StoredAccount[]): Promise<boolean> {
  let changed = false;
  for (const { id, accountInfo: info, isActive } of accounts) {
    if (isActive || !info.userId || !info.accountId) continue;
    try {
      const snapshot = parseAccountInfo(await loadAccountAuth(id));
      if (!snapshot.subscriptionRecordedAt || snapshot.userId !== info.userId
        || snapshot.accountId !== info.accountId
        || snapshot.subscriptionRecordedAt <= (info.subscriptionRecordedAt ?? 0)) continue;
      await invoke('update_login_reference', {
        accountId: id, workspaceId: info.accountId, userId: info.userId,
        recordedAt: snapshot.subscriptionRecordedAt,
        referencePlanType: snapshot.subscriptionReferencePlanType ?? null,
        activeUntil: snapshot.subscriptionActiveUntil ?? null,
      });
      changed = true;
    } catch {
      // One unavailable login must not prevent the rest of the list from loading.
      continue;
    }
  }
  return changed;
}

export async function deleteAccountAuth(accountId: string): Promise<void> {
  await invoke('delete_account_auth', { accountId });
}
