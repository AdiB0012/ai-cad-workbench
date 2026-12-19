import { afterEach, describe, expect, it } from 'vitest';
import { setLocale } from './i18n/index.svelte';
import { byline, writtenAt } from './intent';

afterEach(() => setLocale('en'));

/** Some ICU versions put a narrow no-break space before AM; the test reads any space as one. */
const plain = (text: string) => text.replace(/[\u00a0\u202f]/g, ' ');

describe('intent records', () => {
  const at = '2026-12-18T09:00:00Z';

  it('shows when a record was written in the local time zone and the UI language', () => {
    expect(plain(writtenAt(at, 'en', 'Europe/Berlin'))).toBe('Dec 18, 2026, 10:00 AM');
    expect(plain(writtenAt(at, 'de', 'Europe/Berlin'))).toBe('18.12.2026, 10:00');
    expect(plain(writtenAt(at, 'en', 'UTC'))).toBe('Dec 18, 2026, 9:00 AM');
  });

  it('shows a time that does not read as it is written', () => {
    expect(plain(writtenAt('yesterday', 'en', 'UTC'))).toBe('yesterday');
    expect(plain(writtenAt('', 'en', 'UTC'))).toBe('');
  });

  it('says who wrote the reason, in the UI language', () => {
    const by = (author: 'ai' | 'user') => plain(byline({ text: 'M3 insert', author, at }, 'UTC'));
    expect(by('ai')).toBe('Written by the AI · Dec 18, 2026, 9:00 AM');
    expect(by('user')).toBe('Written by you · Dec 18, 2026, 9:00 AM');
    setLocale('de');
    expect(by('ai')).toBe('Von der KI · 18.12.2026, 09:00');
  });

  it('names only the author of a record without a time', () => {
    expect(byline({ text: 'M3 insert', author: 'ai', at: '' })).toBe('Written by the AI');
    expect(byline({ text: 'M3 insert', author: 'user', at: ' ' })).toBe('Written by you');
  });
});
