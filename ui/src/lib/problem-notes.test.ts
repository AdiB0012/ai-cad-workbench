import { describe, expect, it, vi } from 'vitest';
import { createMockCore } from './core/mock';
import { noteErrorsOf, saidBy, withNotes } from './problem-notes';

/** What the app's error log got from the window. */
function noted(core: ReturnType<typeof createMockCore>): string[] {
  return core.calls.filter((c) => c.command === 'problem_note').map((c) => (c.args as { text: string }).text);
}

describe('notes for the app’s error log (NF-16)', () => {
  it('keep what the core refuses, without the arguments of the command', async () => {
    const mock = createMockCore();
    const { core } = withNotes(mock, () => 0);
    await expect(core.invoke('keys_save', { provider: 'anthropic', key: 'not a key' })).rejects.toMatchObject({ code: 'key_invalid' });
    await expect(core.invoke('chat_send', { text: 'the plate of my friend' })).rejects.toBeDefined();
    await vi.waitFor(() => expect(noted(mock)).toHaveLength(2));
    expect(noted(mock)[0]).toBe('keys_save failed: key_invalid: a key holds visible ASCII characters only, without spaces');
    expect(noted(mock).join(' ')).not.toMatch(/not a key|friend/);
  });

  it('keep a mesh that cannot be read, and nothing of what works', async () => {
    const mock = createMockCore();
    const { core } = withNotes(mock, () => 0);
    await core.invoke('app_info');
    await expect(core.mesh('abc')).rejects.toThrow('no mesh abc');
    await vi.waitFor(() => expect(noted(mock)).toHaveLength(1));
    expect(noted(mock)[0]).toMatch(/^Error: no mesh abc\n\s+at /);
  });

  it('leave out the same text within a minute, and stop at 200', () => {
    const mock = createMockCore();
    let now = 0;
    const { note } = withNotes(mock, () => now);
    note('the same');
    now = 59_000;
    note('the same');
    expect(noted(mock)).toEqual(['the same']);
    now = 60_000;
    note('the same');
    expect(noted(mock)).toHaveLength(2);
    for (let i = 0; i < 300; i += 1) note(`error ${i}`);
    expect(noted(mock)).toHaveLength(200);
  });

  it('cut a long text, and end when a note itself is refused', async () => {
    const mock = createMockCore();
    const { note } = withNotes(mock, () => 0);
    note('x'.repeat(100_000));
    expect(noted(mock)[0]).toHaveLength(4000);

    const refusing = { ...mock, invoke: vi.fn(() => Promise.reject(new Error('gone'))) };
    withNotes(refusing, () => 0).note('lost');
    await Promise.resolve();
    expect(refusing.invoke).toHaveBeenCalledTimes(1);
  });

  it('keep what nobody caught in the window, and what its code logs as an error', () => {
    const window = new EventTarget() as EventTarget & Pick<Window, 'addEventListener'>;
    const logged: unknown[][] = [];
    const console = { error: (...args: unknown[]) => void logged.push(args) };
    const notes: string[] = [];
    noteErrorsOf(window, console, (text) => notes.push(text));

    window.dispatchEvent(Object.assign(new Event('error'), { error: new TypeError('x is not a function') }));
    window.dispatchEvent(
      Object.assign(new Event('error'), { error: null, message: 'Script error', filename: 'index.js', lineno: 3, colno: 7 }),
    );
    window.dispatchEvent(Object.assign(new Event('unhandledrejection'), { reason: { code: 'io', detail: 'no space left' } }));
    console.error('the renderer stopped:', new Error('context lost'));

    expect(notes[0]).toMatch(/^TypeError: x is not a function\n\s+at /);
    expect(notes[1]).toBe('Script error (index.js:3:7)');
    expect(notes[2]).toBe('unhandled: io: no space left');
    expect(notes[3]).toMatch(/^the renderer stopped: Error: context lost\n\s+at /);
    // The webview's own console still gets it.
    expect(logged).toHaveLength(1);
  });

  it('say what a value says, whatever it is', () => {
    const webkit = new Error('no plate');
    webkit.stack = 'draw@tauri://localhost/index.js:1:2';
    expect(saidBy(webkit)).toBe('Error: no plate\ndraw@tauri://localhost/index.js:1:2');
    webkit.stack = '';
    expect(saidBy(webkit)).toBe('Error: no plate');
    expect(saidBy('text')).toBe('text');
    expect(saidBy({ a: 1 })).toBe('{"a":1}');
    expect(saidBy(undefined)).toBe('undefined');
    const round: Record<string, unknown> = {};
    round.self = round;
    expect(saidBy(round)).toBe('[object Object]');
  });
});
