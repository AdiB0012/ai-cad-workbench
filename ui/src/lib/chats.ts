// How the window names a conversation of the project's list (D-11).
import type { ChatItem, ChatsView, ChatView } from './core';
import { locale, t, type MessageKey } from './i18n/index.svelte';

/**
 * When a conversation was last used, in short: the time today, else the
 * day, with the year when it is another one. `timeZone` is for tests; the
 * window leaves it out and gets the computer's own. Empty for a time that
 * does not read.
 */
export function usedAt(at: string, now: Date = new Date(), lang: string = locale(), timeZone?: string): string {
  const date = new Date(at);
  if (Number.isNaN(date.getTime())) return '';
  const day = (of: Date) => new Intl.DateTimeFormat('en-CA', { dateStyle: 'short', timeZone }).format(of);
  if (day(date) === day(now)) return new Intl.DateTimeFormat(lang, { timeStyle: 'short', timeZone }).format(date);
  const sameYear = day(date).slice(0, 4) === day(now).slice(0, 4);
  return new Intl.DateTimeFormat(lang, {
    day: 'numeric',
    month: 'short',
    ...(sameYear ? {} : { year: 'numeric' }),
    timeZone,
  }).format(date);
}

/** What the list calls a conversation: its first request, or what stands in for one. */
export function chatName(item: ChatItem): string {
  if (item.error !== null) return t('chats.unreadable');
  if (item.first !== '') return item.first;
  return t(item.images > 0 ? 'chats.imagesOnly' : 'chats.untitled');
}

/** Why the user stays in the conversation for now: the assistant works, or something of it waits for them. */
export function chatHeld(chat: ChatView): MessageKey | null {
  if (chat.turn !== null) return 'failure.turn_running';
  if (chat.waiting === 'review' || chat.waiting === 'run') return 'failure.review_waiting';
  if (chat.waiting === 'confirmation') return 'failure.confirmation_waiting';
  return null;
}

/** The earlier conversations the command palette offers: the last few, as the digit keys pick them. */
export function recentChats(chats: ChatsView): Set<string> {
  return new Set(chats.items.slice(0, 9).map((item) => item.id));
}
