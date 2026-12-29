import { t } from '../i18n';
import { useEffect, useRef, useState } from 'react';
import { Icon } from './Icon';

interface SwitchRestartDialogProps {
  accountName: string;
  onClose: () => void;
  onConfirm: (rememberChoice: boolean) => void;
}

export function SwitchRestartDialog({ accountName, onClose, onConfirm }: SwitchRestartDialogProps) {
  const [remember, setRemember] = useState(false);
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const element = dialog.current;
    element?.showModal();
    return () => element?.close();
  }, []);
  return <dialog ref={dialog} className="deck-modal deck-restart" aria-labelledby="restart-label"
    onCancel={event => {event.preventDefault(); onClose();}}>
    <div className="deck-modal-head"><h2 id="restart-label">{t("切换账号并重启桌面端？")}</h2>
      <button className="deck-mini" aria-label={t("关闭确认")} onClick={onClose}><Icon name="close" size={19}/></button>
    </div>
    <div className="deck-modal-scroll">
      <section><div>{t("将切换到")} <strong className="break-all">{accountName}</strong>{t("，再打开 Codex 桌面端。")}</div>
        <p>{t("请先保存正在进行的工作。若桌面端无法正常退出，将停止切换，不会强制关闭或重启命令行。")}</p>
        <label className="deck-check"><input type="checkbox" checked={remember} onChange={event => setRemember(event.target.checked)}/>{t("以后自动重启，不再询问")}</label>
      </section>
    </div>
    <div className="deck-modal-foot">
      <button className="deck-button" onClick={onClose}>{t("取消")}</button>
      <button className="deck-button deck-primary" onClick={() => onConfirm(remember)}>{t("切换并重启")}</button>
    </div>
  </dialog>;
}
export default SwitchRestartDialog;
