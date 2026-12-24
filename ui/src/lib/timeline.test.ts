import { describe, expect, it, vi } from 'vitest';
import type { HistoryEntry, HistoryPage } from './core';
import { Timeline } from './timeline.svelte';

const FIRST = 2 ** 32;
const SECOND = 2 * FIRST;

const entry = (id: number, label = `Step ${id}`): HistoryEntry => ({
  kind: 'change', id, at: '2026-12-19T11:40:00Z', by: 'hand', label, parts: [], parameters: [], step: null, undone: null, lost: false, chat: null,
});

const page = (stamp: number, entries: HistoryEntry[], whole = false): HistoryPage => ({ whole, stamp, reading: false, broken: 0, entries });

/** A core whose answers the test gives, in the order they are asked for. */
function asked() {
  const waiting: { since: number | null; answer: (page: HistoryPage) => void }[] = [];
  const timeline = new Timeline((since) => new Promise((answer) => waiting.push({ since, answer })));
  const labels = () => timeline.entries.map((e) => e.label);
  return { timeline, waiting, labels };
}

describe('the timeline in the window', () => {
  it('asks for what changed since the page it has, and puts it in its place', async () => {
    const { timeline, waiting, labels } = asked();
    expect(timeline.loaded).toBe(false);
    void timeline.follow(FIRST + 2);
    expect(waiting[0]!.since).toBeNull();
    waiting[0]!.answer(page(FIRST + 2, [entry(10), entry(11)], true));
    await vi.waitFor(() => expect(labels()).toEqual(['Step 10', 'Step 11']));
    expect(timeline.loaded).toBe(true);

    // The one it has asks for nothing.
    await timeline.follow(FIRST + 2);
    expect(waiting).toHaveLength(1);

    void timeline.follow(FIRST + 4);
    expect(waiting[1]!.since).toBe(FIRST + 2);
    // An entry changed, one is new, and one of an earlier session was read since.
    waiting[1]!.answer(page(FIRST + 4, [entry(3), entry(10, 'Undone'), entry(12)]));
    await vi.waitFor(() => expect(labels()).toEqual(['Step 3', 'Undone', 'Step 11', 'Step 12']));
  });

  it('asks one question at a time, and once more when it is behind after it', async () => {
    const { timeline, waiting, labels } = asked();
    void timeline.follow(FIRST + 1);
    void timeline.follow(FIRST + 2);
    void timeline.follow(FIRST + 3);
    expect(waiting).toHaveLength(1);
    waiting[0]!.answer(page(FIRST + 1, [entry(1)], true));
    await vi.waitFor(() => expect(waiting).toHaveLength(2));
    expect(waiting[1]!.since).toBe(FIRST + 1);
    waiting[1]!.answer(page(FIRST + 3, [entry(2), entry(3)]));
    await vi.waitFor(() => expect(labels()).toHaveLength(3));
    // An answer ahead of the stamp it was asked for ends it too.
    void timeline.follow(FIRST + 4);
    waiting[2]!.answer(page(FIRST + 6, [entry(4)]));
    await vi.waitFor(() => expect(labels()).toHaveLength(4));
    expect(waiting).toHaveLength(3);
  });

  it('never shows one project the entries of another', async () => {
    const { timeline, waiting, labels } = asked();
    void timeline.follow(FIRST + 1);
    waiting[0]!.answer(page(FIRST + 1, [entry(1, 'Old')], true));
    await vi.waitFor(() => expect(timeline.loaded).toBe(true));
    void timeline.follow(FIRST + 2);
    // The next project opens while the question about the first is under way.
    void timeline.follow(SECOND);
    expect(labels()).toEqual([]);
    expect(timeline.loaded).toBe(false);
    waiting[1]!.answer(page(FIRST + 2, [entry(2, 'Old too')]));
    await vi.waitFor(() => expect(waiting).toHaveLength(3));
    expect(labels()).toEqual([]);
    expect(waiting[2]!.since).toBeNull();
    waiting[2]!.answer(page(SECOND, [entry(1, 'New')], true));
    await vi.waitFor(() => expect(labels()).toEqual(['New']));
  });

  it('tries again with the next change after a question that failed', async () => {
    const said = vi.spyOn(console, 'error').mockImplementation(() => {});
    let fails = true;
    const timeline = new Timeline(() => (fails ? Promise.reject(new Error('gone')) : Promise.resolve(page(FIRST + 2, [entry(1)], true))));
    await timeline.follow(FIRST + 1);
    expect(timeline.loaded).toBe(false);
    expect(said).toHaveBeenCalledOnce();
    fails = false;
    await timeline.follow(FIRST + 2);
    expect(timeline.entries).toHaveLength(1);
    said.mockRestore();
  });
});
