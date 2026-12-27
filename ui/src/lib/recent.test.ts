import { describe, expect, it, vi } from 'vitest';
import type { Core, FixesView, RecentItem, RecoveryView } from './core';
import { CoreState } from './core-state.svelte';
import { createMockCore, emptyChat } from './core/mock';
import { mockResolution } from './core/mock-resolution';
import { parentName, recentNames, showsStart, switchHeld } from './recent';

const item = (folder: string, name: string): RecentItem => ({
  folder,
  name,
  opened_at: '2026-12-23T10:46:30Z',
  opened_before: null,
  picture: null,
  missing: false,
});

describe('the projects opened last (ACW-96)', () => {
  it('names two of one name by the folder above them', () => {
    const names = recentNames([
      item('/work/2026/car', 'car'),
      item('C:\\Users\\me\\old\\car', 'car'),
      item('/work/wing', 'wing'),
      item('/car', 'car'),
    ]);
    expect([...names.values()]).toEqual(['car (2026)', 'car (old)', 'wing', 'car']);
    expect(parentName('/work/wing/')).toBe('work');
    expect(parentName('')).toBe('');
  });

  it('shows the start page only without a project and with one to go on with', () => {
    const state = new CoreState({} as Core);
    expect(showsStart(state)).toBe(false);
    state.recent = { items: [item('/work/wing', 'wing')], error: null };
    expect(showsStart(state)).toBe(true);
    // The first-run guide and a recovery go first.
    state.firstRun = { ...state.firstRun, open: true };
    expect(showsStart(state)).toBe(false);
    state.firstRun = { ...state.firstRun, open: false };
    state.recovery = { name: 'wing' } as RecoveryView;
    expect(showsStart(state)).toBe(false);
    state.recovery = null;
    state.project = { name: 'wing', folder: '/work/wing', revision: 0, saved: true, save_error: null, made_for: null, resolution: mockResolution('fine', null) };
    expect(showsStart(state)).toBe(false);
  });

  it('goes to no other project while something would be lost', () => {
    const state = new CoreState({} as Core);
    expect(switchHeld(state)).toBeNull();
    state.chat = { ...emptyChat('m'), turn: 3 };
    expect(switchHeld(state)).toBe('failure.turn_running');
    state.chat = { ...emptyChat('m'), waiting: 'approval' };
    expect(switchHeld(state)).toBeNull();
    state.fixes = { previewing: 0 } as FixesView;
    expect(switchHeld(state)).toBe('failure.fix_waiting');
    state.recovery = { name: 'wing' } as RecoveryView;
    expect(switchHeld(state)).toBe('failure.recovery_waiting');
  });

  it('opens one while other commands go on, and one at a time', async () => {
    const core = createMockCore();
    const state = new CoreState(core);
    await state.start();
    core.recent([item('/projects/gearbox', 'gearbox'), item('/gone', 'wing')], ['/gone']);
    const release = core.hold('recent_open');
    const opening = state.openRecent('/gone');
    expect(state.openingRecent).toBe('/gone');
    expect(await state.openRecent('/projects/gearbox')).toBe(false);
    expect(await state.setLocalOnly(true)).toBe(true);
    release();
    expect(await opening).toBe(false);
    expect(state.failure?.code).toBe('recent_missing');
    expect(state.openingRecent).toBeNull();
    await vi.waitFor(() => expect(state.recent.items.map((i) => i.missing)).toEqual([false, true]));
    expect(await state.openRecent('/projects/gearbox')).toBe(true);
    expect(state.project?.name).toBe('gearbox');
    expect(state.failure).toBeNull();
  });
});
