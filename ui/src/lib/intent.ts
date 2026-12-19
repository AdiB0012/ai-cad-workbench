// How the window shows an intent record: why a feature exists, who wrote
// it and when (F-207, D-09). The core stamps the time in UTC; the window
// shows it in the computer's time zone, in the UI's language.
import type { IntentView } from './core/types';
import { locale, t } from './i18n/index.svelte';

/**
 * When a record was written, as a date and a time in `lang`. `timeZone`
 * is for tests; the window leaves it out and gets the computer's own. A
 * time that does not read shows as it is written.
 */
export function writtenAt(at: string, lang: string = locale(), timeZone?: string): string {
  const date = new Date(at);
  if (Number.isNaN(date.getTime())) {
    return at;
  }
  return new Intl.DateTimeFormat(lang, { dateStyle: 'medium', timeStyle: 'short', timeZone }).format(date);
}

/**
 * Who wrote a record and when, as one line, such as "Written by the AI ·
 * Dec 18, 2026, 10:00 AM". A record without a time names only who wrote it.
 */
export function byline(intent: IntentView, timeZone?: string): string {
  const when = writtenAt(intent.at, locale(), timeZone).trim();
  const ai = intent.author === 'ai';
  if (when === '') {
    return t(ai ? 'intent.byAiUndated' : 'intent.byUserUndated');
  }
  return t(ai ? 'intent.byAi' : 'intent.byUser', { when });
}
