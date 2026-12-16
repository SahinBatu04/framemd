import { en } from './en';
import { tr } from './tr';

export type Locale = 'en' | 'tr';
export type UiMode = 'simple' | 'detailed';

export const messages: Record<Locale, Record<string, string>> = {
  en,
  tr,
};

export function t(locale: Locale, key: string, params?: Record<string, unknown>): string {
  const table = messages[locale] ?? messages.en;
  let template = table[key] ?? messages.en[key] ?? key;
  if (params) {
    for (const [k, v] of Object.entries(params)) {
      template = template.replaceAll(`{${k}}`, String(v ?? ''));
    }
  }
  return template;
}
