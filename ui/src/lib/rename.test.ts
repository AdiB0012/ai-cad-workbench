import { describe, expect, it } from 'vitest';
import { Actions } from './actions';
import { CoreState } from './core-state.svelte';
import { createMockCore } from './core/mock';
import { fullName, partName } from './names.svelte';
import { canRename, registerRename, renameTarget } from './rename';
import { View } from './view.svelte';

/** A window on a mocked project, with the action behind F2. */
async function open(project: string) {
  const core = createMockCore();
  const state = new CoreState(core);
  await state.start();
  await state.loadTools();
  await state.run('project_open', { folder: `/projects/${project}` });
  const actions = new Actions();
  const view = new View();
  registerRename(actions, state, view);
  const call = (tool: string, input: Record<string, unknown>) => state.edit(tool, input, `Edit ${tool}`);
  return { core, state, actions, view, call };
}

describe('renaming (D-03, F-107)', () => {
  it('takes what was picked last: a feature in the tree, or the part in the view', async () => {
    const { state, actions, view } = await open('gearbox');
    expect(renameTarget(state)).toBeNull();
    expect(actions.isEnabled('rename')).toBe(false);

    state.select('motor_mount', 'corners');
    expect(renameTarget(state)).toEqual({ part: 'motor_mount', feature: 'corners' });
    await state.selectTarget({ part: { part: 'spur_gear' } }, false);
    expect(renameTarget(state)).toEqual({ part: 'spur_gear', feature: null });
    // Two parts have no one name to change.
    await state.selectTarget({ part: { part: 'motor_mount' } }, true);
    expect(renameTarget(state)).toBeNull();
    // The feature picked in the tree again, while the parts stay selected.
    state.select('motor_mount', 'corners');
    expect(renameTarget(state)).toEqual({ part: 'motor_mount', feature: 'corners' });

    actions.run('rename');
    expect(view.renaming).toEqual({ part: 'motor_mount', feature: 'corners' });
  });

  it('gives a part and a feature a name in one undo step each, and takes it back', async () => {
    const { state, call } = await open('gearbox');
    const before = state.parts.find((p) => p.id === 'motor_mount')!;
    await call('set_name', { part: 'motor_mount', name: '  Motorhalter   vorn ' });
    await call('set_name', { part: 'motor_mount', id: 'corners', name: 'Runde Ecken' });
    expect(fullName('motor_mount', 'corners')).toBe('Motorhalter vorn · Runde Ecken');
    // Nothing else about the part moved.
    const after = state.parts.find((p) => p.id === 'motor_mount')!;
    expect({ ...after, name: before.name, features: before.features }).toEqual(before);

    await state.undo();
    expect(fullName('motor_mount', 'corners')).toBe('Motorhalter vorn · Corners');
    await state.undo();
    expect(partName('motor_mount')).toBe('Motor mount');
    await state.redo();
    expect(partName('motor_mount')).toBe('Motorhalter vorn');
    // Without a name the part is called after its id again.
    await call('set_name', { part: 'motor_mount' });
    expect(partName('motor_mount')).toBe('Motor mount');
  });

  it("refuses another part's name, given or read from its id", async () => {
    const { state, call } = await open('gearbox');
    const refused = await call('set_name', { part: 'spur_gear', name: 'MOTOR mount' });
    expect(refused).toMatchObject({ ok: false, error: { code: 'INVALID_INPUT', field: 'name' } });
    await call('set_name', { part: 'motor_mount', name: 'Base' });
    await call('set_name', { part: 'spur_gear', name: 'Motor mount' });
    // Now the id's own name is the gear's, so the part cannot go back to it.
    expect(await call('set_name', { part: 'motor_mount' })).toMatchObject({ ok: false });
    expect(state.parts.map((p) => p.name)).toEqual(expect.arrayContaining(['Base', 'Motor mount']));
  });

  it('waits while a change waits for the user', async () => {
    const { core, state, actions, view } = await open('gearbox');
    state.select('motor_mount', 'corners');
    expect(canRename(state)).toBe(true);
    core.connectModel('Mock model');
    const plan = { steps: ['Call the gear Ritzel'], assertions: [{ id: 'a1', kind: 'checks_pass' }] };
    const call = (tool: string, input: unknown) => ({ id: tool, tool, input, state: 'ok' as const, code: null, detail: null });
    core.scriptReply({ pieces: ['A plan.'], calls: [call('submit_plan', plan)] });
    core.scriptReply({ pieces: ['Renaming.'], calls: [call('set_name', { part: 'spur_gear', name: 'Ritzel' })] });
    core.scriptReply({ pieces: ['Done.'] });
    await state.sendMessage('Call the gear Ritzel');
    await expect.poll(() => state.chat.plans[0]?.state).toBe('proposed');
    await state.approvePlan(state.chat.plans[0]!.reply, null);
    await expect.poll(() => state.pendingChange?.parts).toMatchObject([
      { part: 'spur_gear', name: 'Ritzel', fields: [{ field: 'name', before: 'Spur gear', after: 'Ritzel' }], features: [] },
    ]);
    // Until Accept the window calls the part what it is called today.
    expect(partName('spur_gear')).toBe('Spur gear');
    expect(canRename(state)).toBe(false);
    expect(actions.isEnabled('rename')).toBe(false);
    actions.run('rename');
    expect(view.renaming).toBeNull();
  });
});
