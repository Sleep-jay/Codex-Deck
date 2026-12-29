import { invoke } from '@tauri-apps/api/core';
import type { AppConfig } from '../types';

// Only invoked by the explicit sync action. Never send unrelated .env values to the WebView.
export async function syncCodexProxyEnv(
  { proxyMode, proxyEnabled, proxyUrl }: Pick<AppConfig, 'proxyMode' | 'proxyEnabled' | 'proxyUrl'>
): Promise<{ path: string; mode: 'written' | 'cleared' }> {
  try {
    return await invoke<{ path: string; mode: 'written' | 'cleared' }>('sync_codex_proxy_env', {
      proxyMode, proxyEnabled, proxyUrl,
    });
  } catch (error) {
    throw error instanceof Error ? error : new Error(String(error));
  }
}
