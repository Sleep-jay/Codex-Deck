export type PlanFilterValue = string;
export type ExpiryFilterValue = 'all' | 'confirmed' | 'missing';
export type LimitFilterValue = 'all' | '0-33' | '33-66' | '66-100';

export type AccountFilterState = {
  plan: PlanFilterValue;
  expiry: ExpiryFilterValue;
  weekly: LimitFilterValue;
  hourly: LimitFilterValue;
};

export const DEFAULT_ACCOUNT_FILTERS: AccountFilterState = {
  plan: 'all',
  expiry: 'all',
  weekly: 'all',
  hourly: 'all',
};
