import { t, proxyText } from '../i18n';
import type { AppConfig } from '../types';
import type { ProxyStatus } from '../hooks/useProxyStatus';

interface StatsSummaryProps {
  config: AppConfig;
  network: ProxyStatus | null;
  onSettings: () => void;
  onToggleRestart: () => void;
  disabled: boolean;
  busy: boolean;
}

export function StatsSummary({ config, network, onSettings, onToggleRestart, disabled, busy }: StatsSummaryProps) {
  const mode = { system: t('跟随系统'), manual: t('手动代理'), direct: t('直连') }[config.proxyMode];
  const detail = network && ['manual', 'windows'].includes(network.source)
    ? network.endpoint || network.summary : network?.summary;
  return <>
    <button className="mast-proxy" type="button" onClick={onSettings} disabled={disabled}
      title={detail ? proxyText(detail) : t('打开代理设置')} aria-label={t('代理 · ') + mode}>
      <span>{t("代理 ·")} {mode}</span>
    </button>
    <button className="reboot" type="button" role="switch" aria-label={t("切号后自动重启桌面端")}
      aria-checked={config.autoRestartCodexOnSwitch} disabled={disabled || busy} onClick={onToggleRestart}>
      {busy ? t('正在保存') : config.autoRestartCodexOnSwitch ? t('重启开启') : t('重启关闭')}
    </button>
  </>;
}
export default StatsSummary;
