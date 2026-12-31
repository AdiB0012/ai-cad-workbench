import { afterEach, describe, expect, it } from 'vitest';
import type { HistoryEntry, HistoryWhat } from './core';
import { changedBy, dayOf, detail, fate, listed, maker, partsIn, printFailed, said } from './history';
import { setLocale } from './i18n/index.svelte';

const PLAIN = { at: '2026-12-19T11:40:00Z', by: 'hand', label: '', parts: [], parameters: [], step: null, undone: null, lost: false, chat: null } as const;

function entry(id: number, more: Partial<HistoryEntry> = {}, what: HistoryWhat = { kind: 'change' }): HistoryEntry {
  return { ...PLAIN, parts: [], parameters: [], ...what, id, ...more } as HistoryEntry;
}

const touched = (...parts: string[]) => parts.map((part) => ({ part, features: [] }));

afterEach(() => setLocale('en'));

describe('the history list', () => {
  const entries = [
    entry(1, { by: 'ai_turn', parts: touched('lid') }),
    entry(2, { parts: touched('lid', 'mount') }),
    entry(3, { by: 'recovery', parts: touched('mount') }),
    entry(4, { by: 'script', parts: touched('mount') }),
    entry(5, { by: 'mcp_client' }),
  ];
  const ids = (list: HistoryEntry[]) => list.map((e) => e.id);

  it('shows the newest first, and keeps what the filter asks for', () => {
    expect(ids(listed(entries, { part: null, by: 'all' }))).toEqual([5, 4, 3, 2, 1]);
    expect(ids(listed(entries, { part: 'lid', by: 'all' }))).toEqual([2, 1]);
    // A fix the user picked is theirs; a script's and another program's entries are nobody's of the two.
    expect(ids(listed(entries, { part: null, by: 'user' }))).toEqual([3, 2]);
    expect(ids(listed(entries, { part: 'lid', by: 'assistant' }))).toEqual([1]);
    expect(entries.map(maker)).toEqual(['Assistant', 'You', 'You', 'Script', 'Other program']);
  });

  it('offers each part it tells of once, those that are gone last', () => {
    expect(partsIn(entries, new Set(['mount']))).toEqual([
      { id: 'mount', name: 'Mount', there: true },
      { id: 'lid', name: 'Lid', there: false },
    ]);
  });

  it('says what an entry is, and what stands beside it', () => {
    const file = 'exports/Motor mount-1f0c55d2-print.3mf';
    const exported = { kind: 'export', tool: 'export', format: null, file, slicer: null } as const;
    const all: [HistoryEntry, string, string][] = [
      [entry(1, { label: 'Set base_t = 5 mm' }), 'Set base_t = 5 mm', ''],
      [entry(1), 'Change', ''],
      [entry(1, { label: 'Mark Lid as printed' }, { kind: 'print', result: 'failed', note: 'It bent', version: '1f', pieces: null }), 'Print failed', 'It bent'],
      [entry(1, {}, { kind: 'print', result: 'ok', note: null, version: '1f', pieces: null }), 'Printed', ''],
      [entry(1, {}, { ...exported, format: 'step', file: 'exports/Lid.step' }), 'Exported as STEP', 'Lid.step'],
      [entry(1, {}, { ...exported, format: 'dxf', file: 'exports/Lid-top.dxf' }), 'Exported as DXF', 'Lid-top.dxf'],
      [entry(1, {}, { ...exported, format: 'glb', file: 'exports/assembly-1f0c55d2.glb' }), 'Exported as glTF', 'assembly-1f0c55d2.glb'],
      [entry(1, {}, exported), 'Exported for the slicer', 'Motor mount-1f0c55d2-print.3mf'],
      [entry(1, {}, { ...exported, slicer: 'Bambu Studio', file: null }), 'Opened in Bambu Studio', ''],
      // A test piece is no print of its part (F-513).
      [entry(1, {}, { kind: 'test_piece', note: 'With PETG' }), 'Test piece printed', 'With PETG'],
      [entry(1, {}, { ...exported, tool: 'start_print', slicer: 'Bambu Connect', file: 'exports/Lid-1f0c55d2-print.gcode.3mf' }), 'Sent to Bambu Connect', 'Lid-1f0c55d2-print.gcode.3mf'],
      [entry(1, {}, { ...exported, tool: 'start_print' }), 'Sliced for the printer', 'Motor mount-1f0c55d2-print.3mf'],
      [entry(1, {}, { ...exported, tool: 'export_test_piece' }), 'Exported a test piece for the slicer', 'Motor mount-1f0c55d2-print.3mf'],
      [entry(1, {}, { ...exported, tool: 'export_test_piece', slicer: 'OrcaSlicer', file: null }), 'Opened a test piece in OrcaSlicer', ''],
    ];
    for (const [one, words, beside] of all) {
      expect(said(one)).toBe(words);
      expect(detail(one)).toBe(beside);
    }
  });

  it('counts the pieces of a print, and of a whole build plate (F-511)', () => {
    const print = (result: 'ok' | 'failed', pieces: number | null) => entry(1, {}, { kind: 'print', result, note: null, version: '1f', pieces });
    expect([print('ok', 1), print('ok', 4), print('failed', 2)].map((entry) => said(entry))).toEqual(['Printed', 'Printed 4 pieces', '2 pieces failed']);

    const good = { part: 'wheel', result: 'ok', pieces: 3, version: '1f' } as const;
    const bad = { ...good, result: 'failed', pieces: 1 } as const;
    const plate = (...prints: (typeof good | typeof bad)[]) => entry(1, {}, { kind: 'plate', plate: 2, prints: [...prints], note: 'One came loose' });
    const all = [plate(good), plate(good, bad), plate(bad)];
    expect(all.map((entry) => said(entry))).toEqual(['Plate 2 printed', 'Plate 2 printed, 1 of 4 pieces failed', 'Plate 2: the print failed']);
    expect(all.map(printFailed)).toEqual([false, true, true]);
    expect(all.map(detail)).toEqual(['One came loose', 'One came loose', 'One came loose']);
    expect([print('ok', 1), print('failed', null), entry(1)].map(printFailed)).toEqual([false, true, false]);
  });

  it('says what became of a step the model does not hold', () => {
    expect(fate(entry(1))).toBeNull();
    expect(fate(entry(1, { undone: '2026-12-19T12:00:00Z' }))?.text).toBe('undone');
    // One that was never saved is gone whatever undo did before.
    expect(fate(entry(1, { undone: '2026-12-19T12:00:00Z', lost: true }))?.text).toBe('not kept');
  });

  it('names a day by how far back it is', () => {
    const now = new Date(2027, 0, 1, 0, 30);
    const at = (...when: [number, number, number, number]) => new Date(...when).toISOString();
    expect(dayOf(at(2027, 0, 1, 0), now)).toBe('Today');
    // An hour ago can be yesterday, and in another year.
    expect(dayOf(at(2026, 11, 31, 23), now)).toBe('Yesterday');
    expect(dayOf(at(2026, 11, 30, 23), now)).toBe('Dec 30, 2026');
    setLocale('de');
    expect(dayOf(at(2027, 0, 1, 0), now)).toBe('Heute');
    expect(dayOf(at(2026, 0, 5, 9), new Date(2026, 5, 1))).toBe('5. Jan.');
    expect(dayOf('soon', now)).toBe('');
  });

  it('selects what an entry changed in the parts that are left', () => {
    const one = entry(1, { parts: [{ part: 'lid', features: ['rim'] }, { part: 'gone', features: [] }] });
    expect(changedBy(one, new Set(['lid', 'mount']))).toEqual({ changed: [{ part: 'lid', features: ['rim'] }] });
    expect(changedBy(one, new Set(['mount']))).toBeNull();
    expect(changedBy(entry(1), new Set(['mount']))).toBeNull();
  });
});
