import { loadAccountAuth } from './vault';
import { loadAccountsStore } from './repository';
import { type AddAccountOptions, addAccount } from './enrollment';
import { type StoredAccount, type CodexAuthConfig } from '../types';
import { t } from '../i18n';
import { invoke } from '@tauri-apps/api/core';

type AccountBackupEntry = {
  alias?: string;
  authConfig: CodexAuthConfig;
};

type AccountsBackupFile = {
  format: 'codex-deck-backup';
  version: '1.0.0';
  exportedAt: string;
  accounts: AccountBackupEntry[];
};

function parseAccountsBackup(data: string): AccountsBackupFile {
  let parsed: Partial<AccountsBackupFile>;
  try {
    parsed = JSON.parse(data) as Partial<AccountsBackupFile>;
  } catch {
    throw new Error(t('备份文件不是有效的 JSON'));
  }

  if (parsed.format !== 'codex-deck-backup') {
    throw new Error(t('无效的备份格式'));
  }

  if (!Array.isArray(parsed.accounts)) {
    throw new Error(t('备份文件缺少账号列表'));
  }

  parsed.accounts.forEach((account, index) => {
    const tokens = account?.authConfig?.tokens;
    const hasValidTokens =
      typeof tokens?.id_token === 'string' &&
      tokens.id_token.trim() &&
      typeof tokens.access_token === 'string' &&
      tokens.access_token.trim() &&
      typeof tokens.refresh_token === 'string' &&
      tokens.refresh_token.trim() &&
      typeof tokens.account_id === 'string' &&
      tokens.account_id.trim();

    if (!hasValidTokens) {
      throw new Error(t("备份文件中的第 {0} 个账号缺少完整凭证", index + 1));
    }
  });

  return {
    format: 'codex-deck-backup',
    version: '1.0.0',
    exportedAt: parsed.exportedAt || new Date().toISOString(),
    accounts: parsed.accounts,
  };
}
export async function exportAccountsBackup(): Promise<string> {
  const store = await loadAccountsStore();

  const accounts = await Promise.all(
    store.accounts.map(async (account) => ({
      alias: account.alias || undefined,
      authConfig: await loadAccountAuth(account.id),
    }))
  );

  const backup: AccountsBackupFile = {
    format: 'codex-deck-backup',
    version: '1.0.0',
    exportedAt: new Date().toISOString(),
    accounts,
  };

  return JSON.stringify(backup, null, 2);
}

export async function importAccountsBackup(
  backupJson: string
): Promise<{ importedCount: number }> {
  const backup = parseAccountsBackup(backupJson);

  for (const account of backup.accounts) {
    await addAccount(account.authConfig, account.alias, { allowMissingIdentity: true });
  }

  return { importedCount: backup.accounts.length };
}


/**
 * 从文件导入账号
 */
export async function importAccountFromFile(
  filePath: string,
  options: AddAccountOptions = {}
): Promise<StoredAccount> {
  const content = await invoke<string>('read_file_content', { filePath });
  const authConfig = JSON.parse(content) as CodexAuthConfig;
  return addAccount(authConfig, undefined, options);
}
