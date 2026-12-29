import { t } from '../i18n';
import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { AppConfig } from '../types';

type ProxyConfig = Pick<AppConfig, 'proxyMode' | 'proxyEnabled' | 'proxyUrl'>;
export type ProxyStatus = {
  mode: string;
  source: string;
  endpoint: string | null;
  summary: string;
  autoConfig: boolean;
};

export function useProxyStatus({ proxyMode, proxyEnabled, proxyUrl }: ProxyConfig, ready: boolean) {
  const [status, setStatus] = useState<ProxyStatus | null>(null);
  useEffect(() => {
    if (!ready) return;
    let disposed = false;
    let pending = false;
    const refresh = async () => {
      if (pending || document.hidden) return;
      pending = true;
      try {
        const next = await invoke<ProxyStatus>('get_proxy_status', { proxyMode, proxyEnabled, proxyUrl });
        if (!disposed) setStatus(next);
      } catch {
        if (!disposed) setStatus({
          mode: proxyMode, source: 'unavailable', endpoint: null,
          summary: t('读取代理失败，请检查网络设置'), autoConfig: false,
        });
      } finally {
        pending = false;
      }
    };
    void refresh();
    window.addEventListener('focus', refresh);
    window.addEventListener('online', refresh);
    document.addEventListener('visibilitychange', refresh);
    const timer = proxyMode === 'system' ? window.setInterval(refresh, 15_000) : undefined;
    return () => {
      disposed = true;
      window.removeEventListener('focus', refresh);
      window.removeEventListener('online', refresh);
      document.removeEventListener('visibilitychange', refresh);
      window.clearInterval(timer);
    };
  }, [proxyMode, proxyEnabled, proxyUrl, ready]);
  return ready && status?.mode === proxyMode ? status : null;
}
