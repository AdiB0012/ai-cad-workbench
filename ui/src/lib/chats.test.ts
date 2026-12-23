import { describe, expect, it } from 'vitest';
import { chatHeld, chatName, recentChats, usedAt } from './chats';
import type { ChatItem } from './core';
import { emptyChat } from './core/mock';

const item = (over: Partial<ChatItem> = {}): ChatItem => ({
  id: 'chat-1',
  at: '2026-12-23T10:46:30Z',
  first: 'A mount for the motor.',
  images: 0,
  error: null,
  ...over,
});

describe('the conversations of a project (D-11)', () => {
  it('says when one was used: the time today, else the day', () => {
    const now = new Date('2026-12-23T18:00:00Z');
    const at = (text: string, lang = 'en-GB', zone = 'Europe/Berlin') => usedAt(text, now, lang, zone);
    expect(at('2026-12-23T10:46:30Z')).toBe('11:46');
    expect(at('2026-12-22T10:46:30Z')).toBe('22 Dec');
    expect(at('2026-12-22T10:46:30Z', 'de')).toBe('22. Dez.');
    expect(at('2025-12-23T10:46:30Z')).toBe('23 Dec 2025');
    // The day is the computer's own, not UTC's.
    expect(at('2026-12-22T23:30:00Z')).toBe('00:30');
    expect(at('not a time')).toBe('');
    expect(at('')).toBe('');
  });

  it('names one by its first request, or by what stands in for it', () => {
    expect(chatName(item())).toBe('A mount for the motor.');
    expect(chatName(item({ first: '', images: 2 }))).toBe('An image without text');
    expect(chatName(item({ first: '' }))).toBe('Without text');
    expect(chatName(item({ error: 'line 2 is not a step' }))).toBe('Cannot be read');
  });

  it('keeps the user in the conversation while something of it is open', () => {
    const chat = emptyChat('m');
    expect(chatHeld(chat)).toBeNull();
    expect(chatHeld({ ...chat, turn: 3 })).toBe('failure.turn_running');
    expect(chatHeld({ ...chat, waiting: 'review' })).toBe('failure.review_waiting');
    expect(chatHeld({ ...chat, waiting: 'confirmation' })).toBe('failure.confirmation_waiting');
    // A plan and questions wait in the conversation, whatever is shown meanwhile.
    expect(chatHeld({ ...chat, waiting: 'approval' })).toBeNull();
    expect(chatHeld({ ...chat, waiting: 'answers' })).toBeNull();
  });

  it('offers the last few in the palette', () => {
    const items = Array.from({ length: 12 }, (_, i) => item({ id: `chat-${i}` }));
    const recent = recentChats({ items, current: null, save_error: null, foreign: false });
    expect(recent.size).toBe(9);
    expect(recent.has('chat-8')).toBe(true);
    expect(recent.has('chat-9')).toBe(false);
  });
});
