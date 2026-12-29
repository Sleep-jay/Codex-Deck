import { chooseIdentity } from './matching';
import { type StoredAccount, type AccountInfo, type CodexAuthConfig } from '../types';
import { parseAccountInfo } from '../utils/jwt';

export type AccountIdentity = {
  accountId: string | null;
  userId: string | null;
  email: string | null;
};

function normalizeId(value?: string | null): string | null {
  const trimmed = (value ?? '').trim();
  return trimmed.length > 0 ? trimmed : null;
}

export function normalizeEmail(value?: string | null): string | null {
  const trimmed = (value ?? '').trim();
  if (!trimmed) return null;
  if (trimmed.toLowerCase() === 'unknown') return null;
  if (!trimmed.includes('@')) return null;
  return trimmed.toLowerCase();
}

export function buildIdentityFromAccountInfo(accountInfo: AccountInfo): AccountIdentity {
  return {
    accountId: normalizeId(accountInfo.accountId),
    userId: normalizeId(accountInfo.userId),
    email: normalizeEmail(accountInfo.email),
  };
}

export function buildIdentityFromAuthConfig(authConfig: CodexAuthConfig): AccountIdentity {
  let accountInfo: AccountInfo | null = null;
  try {
    accountInfo = parseAccountInfo(authConfig);
  } catch (error) {
    console.log('Failed to parse auth token for identity:', error);
  }

  return {
    accountId: normalizeId(accountInfo?.accountId ?? authConfig.tokens?.account_id),
    userId: normalizeId(accountInfo?.userId),
    email: normalizeEmail(accountInfo?.email),
  };
}

export function areAuthConfigsEquivalent(a: CodexAuthConfig, b: CodexAuthConfig): boolean {
  return (
    (a.OPENAI_API_KEY ?? null) === (b.OPENAI_API_KEY ?? null) &&
    (a.last_refresh ?? '') === (b.last_refresh ?? '') &&
    (a.tokens?.id_token ?? '') === (b.tokens?.id_token ?? '') &&
    (a.tokens?.access_token ?? '') === (b.tokens?.access_token ?? '') &&
    (a.tokens?.refresh_token ?? '') === (b.tokens?.refresh_token ?? '') &&
    (a.tokens?.account_id ?? '') === (b.tokens?.account_id ?? '')
  );
}

export function isEmptyIdentity(identity: AccountIdentity): boolean {
  return !identity.accountId && !identity.userId && !identity.email;
}

export function isIdentityInsufficient(identity: AccountIdentity): boolean {
  return !identity.userId && !identity.email;
}

export function findBestMatch(accounts: StoredAccount[], identity: AccountIdentity, preference: 'recent' | 'active' = 'recent') {
  return chooseIdentity(accounts, identity, preference, account => buildIdentityFromAccountInfo(account.accountInfo));
}

const MISSING_IDENTITY_ERROR = 'missing_account_identity';

export function createMissingIdentityError(): Error {
  const error = new Error(MISSING_IDENTITY_ERROR);
  error.name = 'MissingAccountIdentity';
  return error;
}

export function isMissingIdentityError(error: unknown): boolean {
  if (!(error instanceof Error)) return false;
  return error.message === MISSING_IDENTITY_ERROR || error.name === 'MissingAccountIdentity';
}

export function buildFallbackAccountInfo(identity: AccountIdentity): AccountInfo {
  return {
    email: identity.email ?? 'Unknown',
    planType: 'free',
    accountId: identity.accountId ?? '',
    userId: identity.userId ?? '',
    accountUserId: undefined,
    accountStructure: undefined,
    workspaceName: undefined,
    subscriptionActiveUntil: undefined,
    organizations: [],
  };
}
