import { t } from '../i18n';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Icon } from './Icon';

interface HeaderProps {
  accountCount: number;
  mastStatus?: ReactNode;
  onAddAccount: () => void;
  onQuickLogin: () => void;
  onReadCurrentAccount: () => void;
  onImportBackup: () => void;
  onExportBackup: () => void;
  onRefreshAll: () => void | Promise<void>;
  onSyncCodexProxyEnv: () => void | Promise<void>;
  onOpenSettings: () => void;
  isRefreshingAll: boolean;
  isSyncingCodexProxyEnv: boolean;
  isLoading: boolean;
}

export function Header({
  accountCount, mastStatus, onAddAccount, onQuickLogin, onReadCurrentAccount, onImportBackup, onExportBackup,
  onRefreshAll, onSyncCodexProxyEnv, onOpenSettings, isRefreshingAll, isSyncingCodexProxyEnv, isLoading,
}: HeaderProps) {
  const [menu, setMenu] = useState<'add' | 'tools' | null>(null);
  const actions = useRef<HTMLElement>(null);
  useEffect(() => {
    if (!menu) return;
    const outside = (event: Event) => {
      if (!actions.current?.contains(event.target as Node)) setMenu(null);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        setMenu(null);
        actions.current?.querySelector<HTMLButtonElement>('[aria-expanded=true]')?.focus();
      }
    };
    document.addEventListener('pointerdown', outside);
    document.addEventListener('focusin', outside);
    document.addEventListener('keydown', escape);
    return () => {
      document.removeEventListener('pointerdown', outside);
      document.removeEventListener('focusin', outside);
      document.removeEventListener('keydown', escape);
    };
  }, [menu]);
  const run = (fn: () => void) => () => { setMenu(null); fn(); };
  return (
    <header ref={actions} className="catalog-header">
      <div className="mast"><div className="frame mast-inner">
        <div className="wordmark">
          <img src="/deck.svg" width="35" height="35" alt="" />
          Codex Deck <span className="deck-subtitle">{t("账号台")}</span>
        </div>
        <div className="mast-meta">
          {mastStatus}
          <div className="relative">
            <button className="mast-icon" disabled={isLoading} aria-expanded={menu === 'tools'}
              title={t("更多工具")} aria-label={t("更多工具")} onClick={() => setMenu(menu === 'tools' ? null : 'tools')}>
              <Icon name="menu" size={17}/>
            </button>
            {menu === 'tools' && <div className="deck-menu">
              <button disabled={isLoading || isSyncingCodexProxyEnv} onClick={run(onSyncCodexProxyEnv)}>
                <Icon name="globe"/>{isSyncingCodexProxyEnv ? t('正在同步…') : t('同步代理到 Codex')}
              </button>
              <hr/>
              <button disabled={isLoading} onClick={run(onImportBackup)}><Icon name="import"/>{t("导入备份")}</button>
              <button disabled={!accountCount || isLoading} onClick={run(onExportBackup)}><Icon name="export"/>{t("导出备份")}</button>
            </div>}
          </div>
          <button title={t("设置")} className="mast-icon" aria-label={t("设置")} disabled={isLoading} onClick={run(onOpenSettings)}>
            <Icon name="settings" size={16}/>
          </button>
        </div>
        <div className="intro">
          <div className="rail-bottom">
            {accountCount > 0 && <button className="rail-action" onClick={run(onRefreshAll)}
              disabled={isLoading || isRefreshingAll} aria-busy={isRefreshingAll}>
              {isRefreshingAll ? t('刷新中') : t('刷新账号')}<Icon name="refresh" spin={isRefreshingAll} size={15}/>
            </button>}
            <div className="relative">
              <button className="rail-action primary" disabled={isLoading} aria-expanded={menu === 'add'}
                onClick={() => setMenu(menu === 'add' ? null : 'add')}>
                {t("添加账号")}<Icon name="plus" size={16}/>
              </button>
              {menu === 'add' && <div className="deck-menu">
                <button disabled={isLoading} onClick={run(onQuickLogin)}><Icon name="user"/>{t("快速登录")}</button>
                <button disabled={isLoading} onClick={run(onReadCurrentAccount)}><Icon name="desktop"/>{t("读取当前登录")}</button>
                <button disabled={isLoading} onClick={run(onAddAccount)}><Icon name="folder"/>{t("手动导入 auth")}</button>
              </div>}
            </div>
          </div>
        </div>
      </div></div>
    </header>
  );
}
export default Header;
