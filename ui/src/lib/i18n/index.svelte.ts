// UI strings come from message files: English first, German from day one
// (NF-19). Choosing the language in the UI follows with ACW-73.
import de from './de.json';
import en from './en.json';

export type MessageKey = keyof typeof en;
export type Locale = 'en' | 'de';

const catalogs: Record<Locale, Record<MessageKey, string>> = { en, de };

export const LOCALES: readonly Locale[] = ['en', 'de'];

let current = $state<Locale>('en');

/** The language the UI shows. */
export function locale(): Locale {
  return current;
}

/** Switches the UI language. */
export function setLocale(next: Locale): void {
  current = next;
}

/**
 * The text for `key` in the current language, with each `{name}` replaced
 * by `params[name]`. A missing German text falls back to English.
 */
export function t(key: MessageKey, params: Record<string, string | number> = {}): string {
  const text = catalogs[current][key] ?? catalogs.en[key];
  return text.replace(/\{(\w+)\}/g, (whole, name: string) =>
    name in params ? String(params[name]) : whole,
  );
}

/** Whether `key` names a message, for keys made from the core's codes. */
export function isMessageKey(key: string): key is MessageKey {
  return Object.hasOwn(catalogs.en, key);
}

/** The message for a failed command's code (see `Failure`), in the current language. */
export function failureMessage(code: string): string {
  const key = `failure.${code}`;
  return t(isMessageKey(key) ? key : 'failure.unknown');
}

/** Every message key, for tests. */
export function messageKeys(locale: Locale): string[] {
  return Object.keys(catalogs[locale]).sort();
}
