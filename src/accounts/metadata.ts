import { type AppConfig, type AccountInfo } from '../types';
import { invoke } from '@tauri-apps/api/core';

type AccountWorkspaceMetadata = {
  workspaceName?: string | null;
  accountUserId?: string | null;
  accountStructure?: AccountInfo['accountStructure'];
  planType?: AccountInfo['planType'] | null;
};

function normalizePlanType(
  value: string | null | undefined
): AccountInfo['planType'] | null {
  switch (value) {
    case 'free':
    case 'plus':
    case 'pro':
    case 'team':
      return value;
    default:
      return null;
  }
}

export function mergeLoginAccountInfo(previous: AccountInfo, incoming: AccountInfo): AccountInfo {
  const merged = { ...previous, ...incoming };
  if (previous.subscriptionRecordedAt !== undefined
    && (incoming.subscriptionRecordedAt === undefined
      || incoming.subscriptionRecordedAt <= previous.subscriptionRecordedAt)) {
    merged.subscriptionActiveUntil = previous.subscriptionActiveUntil;
    merged.subscriptionRecordedAt = previous.subscriptionRecordedAt;
    merged.subscriptionReferencePlanType = previous.subscriptionReferencePlanType;
  }
  return merged;
}

export function mergeWorkspaceMetadata(
  accountInfo: AccountInfo,
  metadata: AccountWorkspaceMetadata | null | undefined
): AccountInfo {
  if (!metadata) return accountInfo;

  const currentPlanType = normalizePlanType(accountInfo.planType) ?? 'free';
  const metadataPlanType = normalizePlanType(metadata.planType);
  const accountStructure = metadata.accountStructure ?? accountInfo.accountStructure;

  // The server's current plan is authoritative; upgrades and downgrades are symmetric.
  const mergedPlanType = metadataPlanType ?? currentPlanType;

  return {
    ...accountInfo,
    accountUserId: metadata.accountUserId ?? accountInfo.accountUserId,
    accountStructure,
    workspaceName: metadata.workspaceName ?? accountInfo.workspaceName,
    planType: mergedPlanType,
  };
}

export async function fetchWorkspaceMetadata(
  accountId: string,
  config: AppConfig
): Promise<AccountWorkspaceMetadata | null> {
  try {
    return await invoke<AccountWorkspaceMetadata | null>('get_wham_account_metadata', {
      accountId,
      proxyMode: config.proxyMode,
      proxyEnabled: config.proxyEnabled,
      proxyUrl: config.proxyUrl,
    });
  } catch (error) {
    console.log(`Failed to fetch workspace metadata for account ${accountId}:`, error);
    return null;
  }
}
