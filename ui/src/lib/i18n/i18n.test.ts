import { afterEach, describe, expect, it } from 'vitest';
import { LOCALES, locale, messageKeys, setLocale, systemLocale, t } from './index.svelte';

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

  it('starts in the first system language it has, else English', () => {
    expect(systemLocale(['de-AT'])).toBe('de');
    expect(systemLocale(['DE'])).toBe('de');
    expect(systemLocale(['fr-FR', 'de-DE', 'en-US'])).toBe('de');
    expect(systemLocale(['en-GB', 'de-DE'])).toBe('en');
    expect(systemLocale(['fr-FR'])).toBe('en');
    expect(systemLocale([])).toBe('en');
  });
});
