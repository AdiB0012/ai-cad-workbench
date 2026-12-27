import { afterEach, describe, expect, it } from 'vitest';
import { emptyChat } from './core/mock';
import { setLocale } from './i18n/index.svelte';
import { answers, programNames } from './programs';

const client = (id: number, name: string) => ({ id, name, works: false });

// F-310: how the window names the programs from outside.
describe('programs', () => {
  afterEach(() => setLocale('en'));

  it('names each program once, in the language of the window', () => {
    // Two sessions of Claude Code are two connections of one program.
    const connected = [client(1, 'Claude Code'), client(2, 'Claude Desktop'), client(3, 'Claude Code')];
    expect(programNames(connected)).toBe('Claude Code and Claude Desktop');
    setLocale('de');
    expect(programNames(connected)).toBe('Claude Code und Claude Desktop');
    expect(programNames([])).toBe('');
  });

  it('knows whether somebody answers what the user says', () => {
    expect(answers(emptyChat(null))).toBe(false);
    expect(answers(emptyChat('a model'))).toBe(true);
    expect(answers({ ...emptyChat(null), program: 'Claude Code' })).toBe(true);
  });
});
