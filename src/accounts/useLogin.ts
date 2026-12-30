import { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { useAccountStore } from '../stores/useAccountStore';
import { isMissingIdentityError } from './identity';
import { t } from '../i18n';

interface StartCodexLoginResult {
  status: 'success' | 'timeout' | 'process_error' | 'cancelled';
  authJson?: string;
  changedAt?: string;
  message?: string;
}

type QuickLoginState = {
  isOpen: boolean;
  phase: 'starting' | 'waiting' | 'importing' | 'success' | 'error';
  title: string;
  message: string;
  detail?: string | null;
  canClose?: boolean;
  canCancel?: boolean;
};

const formatChangedAtDetail = (changedAt?: string) => {
  if (!changedAt) return null;
  const value = Number(changedAt);
  if (!Number.isFinite(value)) return changedAt;
  return t("auth 更新时间：{0}", new Date(value).toLocaleString(document.documentElement.lang));
};

export function useLogin(
  confirmIdentity: (json: string) => void,
  onImported: () => void,
  showToast: (message: string, tone: 'warning' | 'success') => void
) {
  const { config, addAccount, syncCurrentAccount, clearError } = useAccountStore();
  const [quickLoginState, setQuickLoginState] = useState<QuickLoginState | null>(null);
  const handleCloseQuickLogin = async () => {
    if (!quickLoginState) return;

    if (quickLoginState.canCancel) {
      setQuickLoginState({
        isOpen: true,
        phase: 'waiting',
        title: t('正在取消快速登录'),
        message: t('正在停止等待授权，请稍候。'),
        detail: null,
        canClose: false,
        canCancel: false,
      });

      try {
        await invoke('cancel_codex_login');
      } catch (currentError) {
        setQuickLoginState({
          isOpen: true,
          phase: 'error',
          title: t('取消快速登录失败'),
          message: currentError instanceof Error ? currentError.message : t('取消登录等待失败'),
          detail: null,
          canClose: true,
          canCancel: false,
        });
      }
      return;
    }

    setQuickLoginState(null);
  };

  const handleQuickLogin = async (targetName?: string) => {
    const loginTitle = targetName ? t('重新登录账号') : t('快速登录并导入');
    setQuickLoginState({
      isOpen: true,
      phase: 'starting',
      title: loginTitle,
      message: t('正在启动 Codex 登录流程，请稍候。'),
      detail: config.codexPath || 'codex',
      canClose: false,
      canCancel: true,
    });

    try {
      setQuickLoginState({
        isOpen: true,
        phase: 'waiting',
        title: loginTitle,
        message: targetName
          ? t('请在浏览器中选择 ') + targetName + t(' 对应的账号并完成登录。以实际授权的账号为准。')
          : t('已启动 Codex 登录，请在浏览器中完成授权。若不想继续，可以直接取消等待。'),
        detail: config.codexPath || 'codex',
        canClose: false,
        canCancel: true,
      });

      await syncCurrentAccount();
      const result = await invoke<StartCodexLoginResult>('start_codex_login', {
        codexPath: config.codexPath,
        timeoutSeconds: 180,
      });

      if (result.status === 'cancelled') {
        setQuickLoginState(null);
        showToast(t('已取消快速登录'), 'warning');
        return;
      }

      if (result.status !== 'success' || !result.authJson) {
        setQuickLoginState({
          isOpen: true,
          phase: 'error',
          title: t('快速登录失败'),
          message: result.message || t('未能完成 Codex 登录。'),
          detail: formatChangedAtDetail(result.changedAt),
          canClose: true,
          canCancel: false,
        });
        return;
      }

      setQuickLoginState({
        isOpen: true,
        phase: 'importing',
        title: loginTitle,
        message: t('已检测到新的 auth 配置，正在导入账号并同步状态。'),
        detail: formatChangedAtDetail(result.changedAt),
        canClose: false,
        canCancel: false,
      });

      try {
        await addAccount(result.authJson);
      } catch (currentError) {
        if (isMissingIdentityError(currentError)) {
          setQuickLoginState(null);
          confirmIdentity(result.authJson);
          clearError();
          return;
        }
        throw currentError;
      }

      await syncCurrentAccount();
      onImported();

      setQuickLoginState({
        isOpen: true,
        phase: 'success',
        title: t('快速登录完成'),
        message: t('账号已成功导入并同步为当前登录状态。'),
        detail: formatChangedAtDetail(result.changedAt),
        canClose: true,
        canCancel: false,
      });
      showToast(t('快速登录并导入成功'), 'success');
    } catch (currentError) {
      setQuickLoginState({
        isOpen: true,
        phase: 'error',
        title: t('快速登录失败'),
        message: currentError instanceof Error ? currentError.message : t('启动 Codex 登录失败'),
        detail: config.codexPath || 'codex',
        canClose: true,
        canCancel: false,
      });
    }
  };

  return { quickLoginState, handleCloseQuickLogin, handleQuickLogin };
}
