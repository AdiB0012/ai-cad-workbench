import { describe, expect, it } from 'vitest';
import { MOCK_APP_INFO, createMockCore } from './mock';
import type { CommandName, Patch } from './types';

describe('mocked core', () => {
  it('answers app_info and records the call', async () => {
    const core = createMockCore();
    await expect(core.invoke('app_info')).resolves.toEqual(MOCK_APP_INFO);
    expect(core.calls).toEqual([{ command: 'app_info', args: {} }]);
  });

  it('keeps the first ready time, like the core', async () => {
    let clock = 812.4;
    const core = createMockCore(undefined, () => clock);
    await expect(core.invoke('ui_ready')).resolves.toBe(812);
    clock = 2000;
    await expect(core.invoke('ui_ready')).resolves.toBe(812);
    await expect(core.invoke('app_info')).resolves.toMatchObject({ start_ms: 812 });
  });

  it('refuses a command it does not know', async () => {
    const core = createMockCore();
    await expect(core.invoke('delete_everything' as CommandName)).rejects.toThrow('not found');
  });

  it('sends a patch for each change, like the core', async () => {
    const core = createMockCore();
    const patches: Patch[] = [];
    await core.listen('state:patch', (patch) => patches.push(patch));

    await expect(core.invoke('project_open', { folder: '/projects/gearbox' })).resolves.toEqual({ revision: 1 });
    // The patch comes after the answer.
    expect(patches).toEqual([]);
    await expect(core.invoke('project_open', { folder: '/projects/gearbox' })).resolves.toEqual({ revision: 1 });
    await expect(core.invoke('edit_undo', { based_on: 0 })).resolves.toEqual({ revision: 2 });
    await expect.poll(() => patches.length).toBe(2);
    expect(patches.map((p) => [p.base, p.revision])).toEqual([
      [0, 1],
      [1, 2],
    ]);
    expect(Object.keys(patches[0]?.set ?? {}).sort()).toEqual(['history', 'parameters', 'parts', 'project']);
    // Undoing `Set plate_h` puts back the parameter it changed.
    expect(Object.keys(patches[1]?.set ?? {}).sort()).toEqual(['history', 'parameters', 'project']);
    expect(patches[1]?.set.parameters?.find((p) => p.name === 'plate_h')?.expression).toBe('base_t * 10');
    await expect(core.invoke('project_snapshot')).resolves.toMatchObject({ revision: 2 });
  });

  it('refuses a step on an older model, as the core does', async () => {
    const core = createMockCore();
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    await expect(core.invoke('edit_undo', { based_on: 3 })).rejects.toMatchObject({ code: 'stale' });
    await expect(core.invoke('edit_redo', { based_on: 0 })).rejects.toMatchObject({ code: 'nothing_to_redo' });
  });

  it('can lose patches, so the UI meets a gap', async () => {
    const core = createMockCore();
    const patches: Patch[] = [];
    await core.listen('state:patch', (patch) => patches.push(patch));
    core.dropPatches(1);
    await core.invoke('project_open', { folder: '/projects/gearbox' });
    await core.invoke('project_close');
    await expect.poll(() => patches.map((p) => p.base)).toEqual([1]);
  });

  it('holds a crashed project until the user answers', async () => {
    const core = createMockCore();
    await core.invoke('project_open', { folder: '/projects/crashed' });
    const { slices } = await core.invoke('project_snapshot');
    expect(slices.project).toBeNull();
    expect(slices.recovery).toMatchObject({ name: 'crashed', edits: ['Set base_t', 'Set plate_h'] });
    await expect(core.invoke('edit_undo', { based_on: 0 })).rejects.toMatchObject({ code: 'recovery_waiting' });

    await core.invoke('project_recover', { restore: false });
    const after = await core.invoke('project_snapshot');
    expect(after.slices.recovery).toBeNull();
    expect(after.slices.history.undo).toEqual([]);
  });

  it('makes a project only in a new folder', async () => {
    const core = createMockCore();
    await expect(core.invoke('project_create', { folder: '/projects/gearbox' })).rejects.toMatchObject({
      code: 'not_empty',
    });
    await core.invoke('project_create', { folder: '/projects/chassis' });
    const { slices } = await core.invoke('project_snapshot');
    expect(slices.project).toMatchObject({ name: 'chassis', saved: true });
    expect(slices.parts).toEqual([]);
  });
});
