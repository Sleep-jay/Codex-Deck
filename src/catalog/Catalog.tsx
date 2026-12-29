import { useEffect, useRef, useState } from 'react';
import type { StoredAccount } from '../types';
import { t } from '../i18n';
import { AccountCard } from '../components/AccountCard';
import { AccountFilters } from '../components/AccountFilters';
import { Icon } from '../components/Icon';
import {
  DEFAULT_ACCOUNT_FILTERS,
  type AccountFilterState,
} from '../types/accountFilters';
import { useClock } from './useClock';
import { selectCatalog } from './select';

interface CatalogProps {
  accounts: StoredAccount[];
  controlsDisabled: boolean;
  switchingAccountId: string | null;
  refreshingIds: ReadonlySet<string>;
  handleRefresh: (id: string) => Promise<void>;
  handleSwitchAccount: (account: StoredAccount) => Promise<void>;
  onDelete: (account: StoredAccount) => void;
}

export function Catalog({ accounts, controlsDisabled, switchingAccountId, refreshingIds, handleRefresh, handleSwitchAccount, onDelete }: CatalogProps) {
  const switching = switchingAccountId !== null;
  const nowMs = useClock(accounts);
  const [filters, setFilters] = useState<AccountFilterState>(DEFAULT_ACCOUNT_FILTERS);
  const [query, setQuery] = useState('');
  const [filtersOpen, setFiltersOpen] = useState(false);
  const [attentionOnly, setAttentionOnly] = useState(false);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    function focusSearch(event: KeyboardEvent) {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'f' && input.current && !document.querySelector('dialog[open], .fixed.inset-0')) {
        event.preventDefault();
        input.current.focus();
        input.current.select();
      }
    }
    window.addEventListener('keydown', focusSearch);
    return () => window.removeEventListener('keydown', focusSearch);
  }, []);

  const { availablePlanTypes, search, filterCount, attentionCount, sortedAccounts } =
    selectCatalog(accounts, nowMs, filters, query, attentionOnly);
  const clearFilters = () => {
    setFilters({ ...DEFAULT_ACCOUNT_FILTERS });
    setQuery('');
    setAttentionOnly(false);
  };

  return (
  <section className="deck-list" aria-label={t("账号列表")}>
    <div className="archive-head deck-list-head">
      <h1>{t("账号总览")}</h1>
      <div className="view-filter" aria-label={t("账号筛选")}>
        <button className="scope" type="button" aria-pressed={!attentionOnly} onClick={() => setAttentionOnly(false)}>
          <span>{t("全部账号")}</span><strong>{String(accounts.length).padStart(2, '0')}</strong>
        </button>
        <button className="scope" type="button" aria-pressed={attentionOnly} onClick={() => setAttentionOnly(true)}>
          <span>{t("需要处理")}</span><strong>{String(attentionCount).padStart(2, '0')}</strong>
        </button>
        {!!(filterCount || search || attentionOnly) && <span className="legend-key">
          {sortedAccounts.length} / {accounts.length} {t("个账号")}
        </span>}
      </div>
      <div className="catalog-tools">
        <div className="search deck-search">
          <Icon name="search" size={14}/>
          <input aria-label={t("搜索账号")} ref={input} type="text" placeholder={t("搜索账号或邮箱")} value={query}
            onChange={e => setQuery(e.target.value)} onKeyDown={e => {if (e.key === 'Escape') setQuery('');}} />
          {query ? <button aria-label={t("清除搜索")} onClick={() => setQuery('')}><Icon name="close" size={13}/></button> : <kbd>Ctrl F</kbd>}
        </div>
        <button className="catalog-filter deck-filter-button" aria-label={t("高级筛选")} title={t("高级筛选")}
          aria-expanded={filtersOpen} onClick={() => setFiltersOpen(!filtersOpen)}>
          <Icon name="tune" size={15}/>{filterCount > 0 && <span>{filterCount}</span>}
        </button>
      </div>
    </div>

    {filtersOpen && <div className="deck-filters">
      <AccountFilters filters={filters} availablePlanTypes={availablePlanTypes}
        filteredCount={sortedAccounts.length} totalCount={accounts.length}
        onChange={(next) => setFilters((current) => ({ ...current, ...next }))}
        onClear={() => setFilters({ ...DEFAULT_ACCOUNT_FILTERS })}/>
    </div>}
    <div className="sheet deck-card-grid">
      {sortedAccounts.length === 0 && <div className="deck-no-match">
        {t("找不到符合条件的账号")}
        <button className="deck-button" onClick={clearFilters}>{t("清除搜索和筛选")}</button>
      </div>}
      {sortedAccounts.map(account =>
        <AccountCard key={account.id} account={account} nowMs={nowMs}
          disabled={controlsDisabled}
          onSwitch={() => handleSwitchAccount(account)}
          onDelete={() => onDelete(account)}
          onRefresh={() => handleRefresh(account.id)}
          isRefreshingSelf={refreshingIds.has(account.id)}
          switchingSelf={switchingAccountId === account.id}
          switchLocked={switching}
          refreshIssue={account.usageInfo?.status === 'error' ? t('未能取得最新用量') : undefined}
        />
      )}
    </div>
  </section>
  );
}
