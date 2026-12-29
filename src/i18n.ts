import { invoke } from '@tauri-apps/api/core';
import messages from './en.json';

import languages from './languages.json';

export type Locale = keyof typeof languages;
export type Language = 'system' | Locale;
const packs = import.meta.glob<Record<string, string>>('./locales/*.json', { eager: true, import: 'default' });

export function resolveLanguage(tag: string): Locale {
  const normalized = tag.replaceAll('_', '-').toLowerCase();
  const base = normalized.split('-')[0];
  if (base === 'zh') return /-(tw|hk|mo|hant)(-|$)/.test(normalized) ? 'zh-TW' : 'zh-CN';
  return Object.hasOwn(languages, base) ? base as Locale : 'en';
}

let system = resolveLanguage(navigator.language);
let translations: Record<string, string> = {};

export async function detectLanguage() {
  const native = await invoke<string>('system_language').catch(() => null);
  if (typeof native === 'string' && native) system = resolveLanguage(native);
}

export function setLanguage(language?: Language) {
  const current = !language || language === 'system' ? system : resolveLanguage(language);
  translations = current === 'zh-CN' ? {} : packs['./locales/' + current + '.json'] ?? messages;
  document.documentElement.lang = current;
  document.documentElement.dir = ['ar', 'fa'].includes(current) ? 'rtl' : 'ltr';
  document.title = 'Codex Deck · ' + t('账号台');
}

export function t(key: string, ...args: unknown[]): string {
  const message = Object.hasOwn(translations, key) ? translations[key] : key;
  return args.length ? message.replace(/\{(\d+)\}/g, (_, i) => String(args[Number(i)])) : message;
}

export function proxyText(text: string) {
  return text.split(' · ').map(part => t(part)).join(' · ');
}
