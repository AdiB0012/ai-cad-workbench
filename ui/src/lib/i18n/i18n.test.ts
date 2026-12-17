import { afterEach, describe, expect, it } from 'vitest';
import { LOCALES, locale, messageKeys, setLocale, t } from './index.svelte';

afterEach(() => setLocale('en'));

describe('messages', () => {
  it('German has exactly the English keys', () => {
    expect(messageKeys('de')).toEqual(messageKeys('en'));
  });

  it('no message is empty', () => {
    for (const lang of LOCALES) {
      setLocale(lang);
      for (const key of messageKeys(lang)) {
        expect(t(key as Parameters<typeof t>[0]).trim(), `${lang}:${key}`).not.toBe('');
      }
    }
  });

  it('fills in parameters and leaves unknown ones visible', () => {
    expect(t('status.version', { version: '0.1.0' })).toBe('Version 0.1.0');
    expect(t('status.version')).toBe('Version {version}');
  });

  it('switches language', () => {
    expect(locale()).toBe('en');
    expect(t('mode.print')).toBe('Print prep');
    setLocale('de');
    expect(t('mode.print')).toBe('Druckvorbereitung');
  });
});
