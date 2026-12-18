// UI strings come from message files: English first, German from day one
// (NF-19). The window starts in the system language; the status bar and the
// general settings switch it (ACW-73).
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
 * The language to start in: the first of the system's languages that the
 * app has, else English (NF-19). Only the language counts, not the region:
 * `de-AT` is German.
 */
export function systemLocale(languages: readonly string[] = systemLanguages()): Locale {
  for (const tag of languages) {
    const language = tag.toLowerCase().split('-')[0];
    const match = LOCALES.find((l) => l === language);
    if (match) {
      return match;
    }
  }
  return 'en';
}

function systemLanguages(): readonly string[] {
  if (typeof navigator === 'undefined') {
    return [];
  }
  return navigator.languages.length > 0 ? navigator.languages : [navigator.language];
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
