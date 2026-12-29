import { useCallback, useEffect, useRef, type RefObject } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { useAccountStore } from '../stores/useAccountStore';
import type { AppConfig } from '../types';
import { t } from '../i18n';

type CloseAction = Exclude<AppConfig['closeBehavior'], 'ask'>;

export function useDesktop(ready: boolean, switching: RefObject<boolean>, prompt: (open: boolean) => void) {
  const closing = useRef(false);
  const cooldown = useRef(0);
  const accounts = useAccountStore(state => state.accounts);
  const behavior = useAccountStore(state => state.config.closeBehavior);
  const language = useAccountStore(state => state.config.language);

  const close = useCallback(async (action: CloseAction, remember = false) => {
    if (closing.current || switching.current) return;
    closing.current = true;
    prompt(false);
    const { updateConfig, setError } = useAccountStore.getState();
    try {
      if (remember) await updateConfig({ closeBehavior: action });
      if (action === 'tray') cooldown.current = Date.now() + 800;
      await invoke(action === 'tray' ? 'hide_to_tray' : 'exit_application');
    } catch (err) {
      cooldown.current = 0;
      setError(err instanceof Error ? err.message : String(err || t('最小化到托盘失败')));
    } finally {
      closing.current = false;
    }
  }, [switching, prompt]);

  useEffect(() => {
    const shell = getCurrentWindow();
    const disposers = new Set<() => void>();
    let disposed = false;
    let loginTimer: ReturnType<typeof setTimeout> | undefined;
    const available = () => !disposed && ready && !switching.current;
    // Listeners resolve independently. Even a late registration after teardown gets removed.
    function register(pending: Promise<() => void>) {
      void pending.then(off => {
        if (disposed) off();
        else disposers.add(off);
      }).catch(error => console.warn('Desktop listener unavailable', error));
    }

    register(shell.onCloseRequested(async event => {
      if (disposed) return;
      event.preventDefault();
      if (switching.current || closing.current || Date.now() < cooldown.current) return;
      const action = useAccountStore.getState().config.closeBehavior;
      if (action === 'ask') prompt(true);
      else await close(action);
    }));
    register(listen('background-usage-refreshed', () => {
      if (available()) void useAccountStore.getState().loadAccounts();
    }));
    register(listen('codex-login-changed', () => {
      if (disposed) return;
      clearTimeout(loginTimer);
      loginTimer = setTimeout(() => {
        if (available()) void useAccountStore.getState().syncCurrentAccount();
      }, 650);
    }));
    register(shell.onFocusChanged(({ payload }) => {
      if (payload && available()) {
        prompt(false);
        void useAccountStore.getState().syncCurrentAccount();
      }
    }));
    return () => {
      disposed = true;
      clearTimeout(loginTimer);
      for (const off of disposers) off();
    };
  }, [ready, switching, prompt, close]);

  useEffect(() => {
    if (ready) void invoke('refresh_tray_menu').catch(error => console.warn('Tray unavailable', error));
  }, [accounts, behavior, language, ready]);
  return close;
}
