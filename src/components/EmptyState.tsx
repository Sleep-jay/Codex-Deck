import { t } from '../i18n';
import { Icon } from './Icon';

export function EmptyState({ onAddAccount }: { onAddAccount: () => void }) {
  return <section className="deck-table deck-no-match">
    <div className="deck-empty-icon"><Icon name="user" size={21}/></div>
    <h2 className="text-lg font-semibold text-[var(--dash-text-primary)]">{t("还没有账号")}</h2>
    <p className="text-[13px]">{t("登录第一个账号，或从右上角「添加账号」读取本机登录。")}</p>
    <button className="deck-button deck-primary" onClick={onAddAccount}><Icon name="plus"/>{t("快速登录")}</button>
  </section>;
}
export default EmptyState;
