import { t, proxyText, type Language } from '../i18n';
import { useEffect, useRef, useState } from 'react';
import type { AppConfig } from '../types';
import type { ProxyStatus } from '../hooks/useProxyStatus';
import languages from '../languages.json';
import { Icon } from './Icon';

interface SettingsModalProps {
  isOpen: boolean;
  config: AppConfig;
  network: ProxyStatus | null;
  onClose: () => void;
  onSave: (config: Partial<AppConfig>) => Promise<void>;
}

const proxyLabels = { system: '跟随系统', direct: '直连', manual: '手动代理' } as const;
const closeLabels = { ask: '每次询问', tray: '最小化到托盘', exit: '退出' } as const;

function normalizeProxy(text: string): string | null {
  const trimmed = text.trim();
  if (/[\r\n\t]/.test(text) || !trimmed || /[\s@?#\\]/.test(trimmed)) return null;
  const value = trimmed.includes('://') ? trimmed : 'http://' + trimmed;
  if (!/^(?:https?|socks5h?):\/\/[^/]+\/?$/i.test(value)) return null;
  try {
    const url = new URL(value);
    if (!url.hostname || url.port === '0') return null;
    if (url.protocol.startsWith('socks') && !url.port) return null;
    return value.replace(/\/$/, '');
  } catch {
    return null;
  }
}

function Choices<T extends string>({ label, options, value, onSelect }: {
  label: string; options: Record<T, string>; value: T; onSelect: (value: T) => void;
}) {
  return <div className="deck-choice" role="group" aria-label={label}>
    {(Object.keys(options) as T[]).map((key) =>
      <button key={key} type="button" aria-pressed={value === key} onClick={() => onSelect(key)}>{t(options[key])}</button>)}
  </div>;
}

function LanguagePicker({ value, onSelect }: { value: Language; onSelect: (locale: Language) => void }) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const options = { system: t('跟随系统'), ...languages };
  const readable = new Intl.DisplayNames([document.documentElement.lang, 'en'], { type: 'language' });
  const english = new Intl.DisplayNames(['en'], { type: 'language' });
  const matches = (Object.keys(options) as Language[]).filter(code => {
    const aliases = code === 'system' ? '' : [readable.of(code), english.of(code)].join(' ');
    return [code, options[code], aliases].join(' ').toLowerCase().includes(query.trim().toLowerCase());
  });
  return <div className="language-picker" role="group" aria-label={t('语言')}
    onKeyDown={e => {
      if (e.key === 'Escape' && open) { e.preventDefault(); e.stopPropagation(); setOpen(false); }
    }}>
    <button type="button" className="deck-field language-toggle" aria-expanded={open}
      onClick={() => { setQuery(''); setOpen(!open); }}>
      <bdi>{options[value] ?? options.system}</bdi><span>{open ? '▴' : '▾'}</span>
    </button>
    {open && <>
      <input autoFocus type="search" className="deck-field" value={query} aria-label={t('语言搜索')}
        placeholder={t('语言搜索')} onChange={e => setQuery(e.target.value)}/>
      <div className="language-list">
        {matches.map(code => <button key={code} type="button" aria-pressed={value === code}
          onClick={() => { onSelect(code); setOpen(false); }}>
          <bdi>{options[code]}</bdi><small aria-hidden="true">{value === code ? '✓' : code === 'system' ? '' : code}</small>
        </button>)}
        {!matches.length && <p>{t('无匹配语言')}</p>}
      </div>
    </>}
  </div>;
}

function SettingsContent({ config, network, onClose, onSave }: Omit<SettingsModalProps, 'isOpen'>) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [language, setLanguage] = useState<Language>(config.language ?? 'system');
  const [theme, setTheme] = useState(config.theme ?? 'system');
  const [interval, setIntervalMinutes] = useState(config.autoRefreshInterval);
  const [codexPath, setCodexPath] = useState(config.codexPath);
  const [closeBehavior, setClose] = useState(config.closeBehavior);
  const [proxyMode, setMode] = useState(config.proxyMode);
  const [restart, setRestart] = useState(config.autoRestartCodexOnSwitch);
  const [skip, setSkip] = useState(config.skipSwitchRestartConfirm);
  const protectedUrl = !!config.proxyUrl && !normalizeProxy(config.proxyUrl);
  const [address, setAddress] = useState(protectedUrl ? '' : config.proxyUrl);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const validAddress = normalizeProxy(address);
  const keepAddress = protectedUrl && !address && config.proxyMode === 'manual';
  const invalid = proxyMode === 'manual' && !validAddress && !keepAddress;
  useEffect(() => {
    const element = dialog.current;
    element?.showModal();
    return () => element?.close();
  }, []);
  const save = async () => {
    if (saving || invalid) return;
    setSaving(true);
    try {
      await onSave({
        theme, language,
        autoRefreshInterval: Math.max(0, Math.round(interval)), codexPath: codexPath.trim() || 'codex',
        closeBehavior, proxyMode, proxyEnabled: proxyMode === 'manual',
        proxyUrl: proxyMode === 'manual' && validAddress ? validAddress : config.proxyUrl,
        autoRestartCodexOnSwitch: restart, skipSwitchRestartConfirm: restart && skip,
      });
      onClose();
    } catch {
      setError(t('未能保存设置，请检查文件权限后重试。'));
    } finally {
      setSaving(false);
    }
  };
  return <dialog ref={dialog} className="deck-modal" aria-labelledby="settings-label"
    onCancel={event => { event.preventDefault(); if (!saving) onClose(); }}>
    <div className="deck-modal-head">
      <h2 id="settings-label">{t("设置")}</h2>
      <button className="deck-mini" aria-label={t("关闭设置")} disabled={saving} onClick={onClose}><Icon name="close" size={19}/></button>
    </div>
    <div className="deck-modal-scroll">
      <section>
        <h3>{t("语言")}</h3>
        <LanguagePicker value={language} onSelect={setLanguage}/>
      </section>
      <section>
        <h3>{t("外观")}</h3>
        <Choices<AppConfig['theme']> label={t("外观")} options={{ system: t('跟随系统'), light: t('浅色'), dark: t('深色') }}
          value={theme} onSelect={setTheme}/>
      </section>
      <section>
        <h3><Icon name="globe"/>{t("网络代理")}</h3>
        <Choices label={t("代理模式")} options={proxyLabels} value={proxyMode} onSelect={setMode}/>
        {proxyMode === 'manual' ? <>
          <input className="deck-field" type="text" autoComplete="off" spellCheck={false} aria-label={t("代理地址")}
            value={address} placeholder={keepAddress ? t('已保存的地址不显示，留空即保留') : 'http://127.0.0.1:7890'}
            aria-invalid={invalid} onChange={event => setAddress(event.target.value)}/>
          <p className={invalid ? 'deck-warn' : ''}>{invalid ? t('请填写有效的代理地址，不含登录信息、路径或参数。') : t('支持 HTTP、HTTPS、SOCKS5 和 SOCKS5H。')}</p>
        </> : <p>{proxyMode === 'system' ? t('查询用量时自动读取 Windows 的代理设置，系统切换后无需手动改地址。') : t('本工具查询用量时不使用代理。')}</p>}
        {network && proxyMode === config.proxyMode && proxyMode === 'system' &&
          <p className="deck-actual">{proxyText(network.summary)}</p>}
        <p>{t("如需修改 Codex 的 .env，请保存后在「更多工具」中单独同步。不会修改 Windows 设置。")}</p>
      </section>
      <section>
        <h3><Icon name="desktop"/>{t("账号切换")}</h3>
        <label className="deck-check"><input type="checkbox" checked={restart} onChange={e => {setRestart(e.target.checked); setSkip(false);}}/>{t("切号后自动重启 Codex 桌面端")}</label>
        <p>{t("重启会关闭桌面窗口，请先保存工作。不会关闭命令行。")}</p>
        {restart && <label className="deck-check"><input type="checkbox" checked={!skip} onChange={e => setSkip(!e.target.checked)}/>{t("每次重启前询问")}</label>}
      </section>
      <section>
        <h3><Icon name="settings"/>{t("常规")}</h3>
        <label className="deck-range">{t("自动刷新")}<input type="range" min="0" max="60" step="1" value={interval} onChange={e => setIntervalMinutes(Number(e.target.value))}/><span>{interval === 0 ? t('关闭') : interval + t(' 分钟')}</span></label>
        {interval > 0 && <p className="text-xs">{t("当前账号跟随 Codex 用量变化同步，空闲时每分钟检查。其他账号按所选间隔更新，到达重置时间后自动检查。")}</p>}
        <label className="deck-path">{t("快速登录的 CLI 路径")}<input type="text" className="deck-field" value={codexPath} onChange={e => setCodexPath(e.target.value)} placeholder="codex"/></label>
        <div>{t("关闭窗口时")}</div>
        <Choices label={t("关闭窗口时")} options={closeLabels} value={closeBehavior} onSelect={setClose}/>
      </section>
    </div>
    <div className="deck-modal-foot">
      {error && <span className="deck-warn" role="alert">{error}</span>}
      <button className="deck-button" onClick={onClose} disabled={saving}>{t("取消")}</button>
      <button className="deck-button deck-primary" disabled={saving || invalid} onClick={save}>{saving ? t('保存中…') : t('保存设置')}</button>
    </div>
  </dialog>;
}

export function SettingsModal({isOpen, ...props}: SettingsModalProps) {
  return isOpen ? <SettingsContent {...props}/> : null;
}
export default SettingsModal;
