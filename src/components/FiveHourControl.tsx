import { t } from '../i18n';
import { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { Icon } from './Icon';
import { formatSubscriptionDate } from '../utils/accountStatus';

interface Schedule {
  enabled: boolean;
  nextMs: number;
  blockedUntilMs: number;
  retryMs: number;
  note: string;
}
interface Props {
  accountId: string;
  name: string;
  plus: boolean;
  enabled: boolean;
  reset?: number;
  nowMs: number;
}

function sendMessage(text: string) {
  return text.split(/(，本周期不再提交)/).map(part => t(part)).join('');
}

export function FiveHourControl({ accountId, name, plus, enabled, reset, nowMs }: Props) {
  const [plan, setPlan] = useState<Schedule>();
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const [open, setOpen] = useState(false);
  const dialog = useRef<HTMLDialogElement>(null);

  useEffect(() => {
    let disposed = false;
    const refresh = () => {
      void invoke<Schedule>('five_hour_state', { accountId }).then(value => {
        if (!disposed) setPlan(value);
      }).catch(() => { if (!disposed) setError(t('无法读取发送设置')); });
    };
    refresh();
    const off = listen<string>('five-hour-changed', event => {
      if (!disposed && event.payload === accountId) refresh();
    });
    return () => {
      disposed = true;
      void off.then(unlisten => unlisten());
    };
  }, [accountId]);

  useEffect(() => {
    if (open) dialog.current?.showModal();
  }, [open]);

  if (!plus && !plan?.enabled) return null;
  const auto = !!plan?.enabled;
  const locked = !!plan?.blockedUntilMs && plan.blockedUntilMs > nowMs;
  const update = async (mode: 'toggle' | 'send') => {
    if (busy) return;
    setBusy(true);
    setError('');
    try {
      const value = mode === 'toggle'
        ? await invoke<Schedule>('set_five_hour_auto', { accountId, enabled: !auto })
        : await invoke<Schedule>('send_five_hour', { accountId });
      setPlan(value);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };
  const next = auto ? Math.max(plan?.nextMs ?? 0, plan?.retryMs ?? 0) : reset;
  return <>
    <button type="button" className="mini deck-mini deck-send" data-auto={auto}
      title={auto ? t('已开启五小时自动发送') : t('五小时发送')} aria-label={name + t(' 五小时发送')}
      onClick={() => { setError(''); setOpen(true); }} disabled={!enabled || busy}>
      <Icon name={busy ? 'refresh' : 'send'} spin={busy}/>
    </button>
    {open && createPortal(
      <dialog ref={dialog} className="deck-modal deck-five" aria-label={t("五小时发送")}
        onCancel={event => { event.preventDefault(); setOpen(false); }}>
        <div className="deck-modal-head">
          <h2>{t("五小时发送")}</h2>
          <button type="button" className="deck-mini" aria-label={t("关闭")} onClick={() => setOpen(false)}><Icon name="close"/></button>
        </div>
        <div className="deck-modal-scroll">
          <section>
            <h3>{name}</h3>
            <div className="deck-send-config"><span>GPT-6-Luna</span><span>{t("低思考强度")}</span><span>{t("临时会话")}</span></div>
            <p>{t("仅向该账号发送一条「1」，会消耗套餐额度。临时会话不加入本地聊天记录，服务端可能保留记录。")}</p>
          </section>
          <section>
            <label className="deck-check">
              <input type="checkbox" checked={auto} onChange={() => void update('toggle')}
                disabled={busy || (!auto && !plus)}/>{t("五小时额度重置后自动发送")}
            </label>
            <p>{t("管理器运行时生效，勾选后立即保存。新周期已使用则跳过，未确认额度恢复时不会发送。")}</p>
            <p>{auto ? t('下次检查') : t('额度重置')}{' · '}{next && next > nowMs ? formatSubscriptionDate(new Date(next)) : t('等待额度确认')}</p>
            {plan?.note && !error && <p role="status">{sendMessage(plan.note)}</p>}
            {error && <p role="alert" className="deck-warn">{sendMessage(error)}</p>}
          </section>
        </div>
        <div className="deck-modal-foot">
          <button type="button" className="deck-button" onClick={() => setOpen(false)}>{t("关闭")}</button>
          <button type="button" className="deck-button deck-primary" disabled={busy || locked || !plus || !enabled}
            onClick={() => void update('send')}><Icon name="send" size={14}/>{busy ? t('处理中…') : locked ? t('本周期已尝试') : t('立即发送 1')}</button>
        </div>
      </dialog>, document.body)}
  </>;
}
