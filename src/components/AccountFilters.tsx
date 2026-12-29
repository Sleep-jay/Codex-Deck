import { t } from '../i18n';
import React from 'react';
import { planLabel } from '../utils/accountStatus';
import type {
  AccountFilterState,
  ExpiryFilterValue,
  LimitFilterValue,
  PlanFilterValue,
} from '../types/accountFilters';

type FilterOption<T extends string> = {
  value: T;
  label: string;
};

interface FilterSelectProps<T extends string> {
  label: string;
  value: T;
  options: FilterOption<T>[];
  onChange: (value: T) => void;
}

interface AccountFiltersProps {
  filters: AccountFilterState;
  availablePlanTypes: Array<Exclude<PlanFilterValue, 'all'>>;
  filteredCount: number;
  totalCount: number;
  onChange: (next: Partial<AccountFilterState>) => void;
  onClear: () => void;
}

const expiryOptions: FilterOption<ExpiryFilterValue>[] = [
  { value: 'all', label: '全部' },
  { value: 'confirmed', label: '计划已同步' },
  { value: 'missing', label: '计划待确认' },
];

const limitOptions: FilterOption<LimitFilterValue>[] = [
  { value: 'all', label: '全部' },
  { value: '0-33', label: '0-33' },
  { value: '33-66', label: '33-66' },
  { value: '66-100', label: '66-100' },
];

function FilterSelect<T extends string>({
  label,
  value,
  options,
  onChange,
}: FilterSelectProps<T>) {
  return (
    <label className="flex items-center gap-2 shrink-0">
      <span className="text-xs font-medium text-[var(--dash-text-secondary)] shrink-0">
        {label}
      </span>
      <div className="relative">
        <select
          value={value}
          onChange={(event) => onChange(event.target.value as T)}
          className="h-9 min-w-[92px] appearance-none rounded-xl border border-[var(--dash-border)] bg-white pl-3 pr-8 text-sm text-[var(--dash-text-primary)] outline-none transition-colors hover:border-slate-300 focus:border-slate-400"
        >
        {options.map((option) => {
          return (
            <option
              key={option.value}
              value={option.value}
            >
              {t(option.label)}
            </option>
          );
        })}
        </select>
        <svg
          className="pointer-events-none absolute right-2.5 top-1/2 h-4 w-4 -translate-y-1/2 text-[var(--dash-text-muted)]"
          fill="none"
          stroke="currentColor"
          viewBox="0 0 24 24"
        >
          <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={2} d="M19 9l-7 7-7-7" />
        </svg>
      </div>
    </label>
  );
}

export const AccountFilters: React.FC<AccountFiltersProps> = ({
  filters,
  availablePlanTypes,
  filteredCount,
  totalCount,
  onChange,
  onClear,
}) => {
  const hasActiveFilters = Object.values(filters).some((value) => value !== 'all');
  const planOptions: FilterOption<PlanFilterValue>[] = [
    { value: 'all', label: t('全部') },
    ...Array.from(new Set([...availablePlanTypes, ...(filters.plan === 'all' ? [] : [filters.plan])]))
      .map(value => ({ value, label: value === 'unknown' ? t('待确认') : planLabel(value) })),
  ];

  return (
    <div className="flex flex-wrap items-center justify-end gap-2">
      <span className="text-xs text-[var(--dash-text-muted)] shrink-0">
        {filteredCount} / {totalCount}
      </span>
      <FilterSelect
        label={t("套餐")}
        value={filters.plan}
        options={planOptions}
        onChange={(value) => onChange({ plan: value })}
      />
      <FilterSelect
        label={t("计划同步")}
        value={filters.expiry}
        options={expiryOptions}
        onChange={(value) => onChange({ expiry: value })}
      />
      <FilterSelect
        label={t("周限额")}
        value={filters.weekly}
        options={limitOptions}
        onChange={(value) => onChange({ weekly: value })}
      />
      <FilterSelect
        label={t("5h 限额")}
        value={filters.hourly}
        options={limitOptions}
        onChange={(value) => onChange({ hourly: value })}
      />
      <button
        type="button"
        onClick={onClear}
        disabled={!hasActiveFilters}
        className="h-9 px-3 rounded-xl border border-[var(--dash-border)] bg-white text-sm text-[var(--dash-text-secondary)] hover:text-[var(--dash-text-primary)] hover:border-slate-300 disabled:opacity-40 disabled:hover:border-[var(--dash-border)]"
      >
        {t("清空")}
      </button>
    </div>
  );
};

export default AccountFilters;
