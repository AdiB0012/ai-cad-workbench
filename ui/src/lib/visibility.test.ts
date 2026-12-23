import { describe, expect, it, vi } from 'vitest';
import { Actions } from './actions';
import { CoreState } from './core-state.svelte';
import { createMockCore } from './core/mock';
import type { SelectTarget } from './core/types';
import { partsPointedAt, pickedParts, registerPartVisibility, registerVisibilityActions } from './visibility';
import { View } from './view.svelte';

/** A window on a project of four parts: nose_cone, side_pod, wheel_front, wheel_rear. */
async function car() {
  const core = createMockCore();
  const state = new CoreState(core);
  await state.start();
  await state.run('project_open', { folder: '/projects/car' });
  const actions = new Actions();
  const view = new View();
  registerVisibilityActions(actions, state, view);
  const removes = state.parts.map((part) => registerPartVisibility(actions, state, view, part.id));
  const fit = vi.fn();
  actions.register({ id: 'viewport.fit', label: () => 'viewport.fit', run: fit });
  const select = (target: SelectTarget, add = false) => state.run('selection_set', { target, add });
  const pick = (part: string, add = false) => select({ part: { part } }, add);
  return { core, state, actions, view, removes, fit, select, pick, hidden: () => [...view.hidden].sort() };
}

describe('which parts the viewport shows (F-109)', () => {
  it('the eye hides one part and shows it again, without the core and without moving the view', async () => {
    const { core, state, actions, view, fit, hidden } = await car();
    const [calls, revision] = [core.calls.length, state.revision];
    expect(actions.get('part.eye.nose_cone').label()).toBe('part.hide');
    actions.run('part.eye.nose_cone');
    expect(hidden()).toEqual(['nose_cone']);
    expect(actions.get('part.eye.nose_cone').label()).toBe('part.show');
    actions.run('part.eye.nose_cone');
    expect(view.hidden.size).toBe(0);
    await Promise.resolve();
    expect(fit).not.toHaveBeenCalled();
    expect(core.calls).toHaveLength(calls);
    expect(state.revision).toBe(revision);
  });

  it('"only" leaves one part and fits the view to it, moves to another, and comes back', async () => {
    const { actions, fit, hidden } = await car();
    const only = actions.get('part.only.wheel_rear');
    expect(only.pressed?.()).toBe(false);
    actions.run('part.only.wheel_rear');
    expect(hidden()).toEqual(['nose_cone', 'side_pod', 'wheel_front']);
    expect(only.pressed?.()).toBe(true);
    await expect.poll(() => fit.mock.calls.length).toBe(1);
    actions.run('part.only.side_pod');
    expect(hidden()).toEqual(['nose_cone', 'wheel_front', 'wheel_rear']);
    expect(only.pressed?.()).toBe(false);
    actions.run('part.only.side_pod');
    expect(hidden()).toEqual([]);
    await expect.poll(() => fit.mock.calls.length).toBe(3);
  });

  it('the keys act on the selected parts, else on the picked feature\'s, and on nothing without either', async () => {
    const { state, actions, view, pick, hidden } = await car();
    expect(actions.forShortcut('I')?.id).toBe('parts.only');
    expect(actions.forShortcut('H')?.id).toBe('parts.hide');
    expect(actions.forShortcut('Shift+H')?.id).toBe('parts.showAll');
    expect(actions.run('parts.only')).toBe(false);
    expect(actions.run('parts.hide')).toBe(false);
    expect(actions.run('parts.showAll')).toBe(false);

    await pick('wheel_front');
    await pick('wheel_rear', true);
    expect(pickedParts(state)).toEqual(['wheel_front', 'wheel_rear']);
    expect(actions.get('parts.only').label()).toBe('parts.onlyThese');
    expect(actions.get('parts.hide').label()).toBe('parts.hideThese');
    actions.run('parts.only');
    expect(hidden()).toEqual(['nose_cone', 'side_pod']);
    actions.run('parts.only');
    expect(hidden()).toEqual([]);

    actions.run('parts.hide');
    expect(hidden()).toEqual(['wheel_front', 'wheel_rear']);
    expect(actions.get('parts.hide').label()).toBe('parts.showThese');
    actions.run('parts.hide');
    expect(hidden()).toEqual([]);
    actions.run('parts.hide');
    actions.run('parts.showAll');
    expect(view.hidden.size).toBe(0);

    await state.run('selection_clear');
    state.select('side_pod', 'body');
    expect(pickedParts(state)).toEqual(['side_pod']);
    expect(actions.get('parts.hide').label()).toBe('parts.hide');
  });

  it('a part that is gone takes its actions with it', async () => {
    const { actions, removes } = await car();
    removes.forEach((remove) => remove());
    expect(actions.has('part.eye.nose_cone')).toBe(false);
    expect(actions.has('part.only.nose_cone')).toBe(false);
  });

  it('a plan that waits points at the parts its checks name, and a waiting change at those it alters', async () => {
    const { core, state } = await car();
    core.connectModel('Mock model');
    expect(partsPointedAt(state)).toEqual([]);
    const plan = {
      steps: ['Make the wheel wider'],
      assertions: [
        { id: 'a1', kind: 'size', part: 'wheel_rear', axis: 'X', min_mm: 40, max_mm: 40 },
        { id: 'a2', kind: 'checks_pass' },
      ],
    };
    core.scriptReply({
      pieces: ['A plan.'],
      calls: [{ id: 'p1', tool: 'submit_plan', input: plan, state: 'ok', code: null, detail: null }],
    });
    await state.run('chat_send', { text: 'Wider wheel' });
    await expect.poll(() => partsPointedAt(state)).toEqual(['wheel_rear']);
    // Approved, the build changes another part: the change that waits for Accept alters that one.
    core.scriptReply({ pieces: ['Building.'], calls: [{ id: 'b1', tool: 'set_feature', input: { part: 'side_pod', id: 'body', set: { distance_mm: 45 } }, state: 'ok', code: null, detail: null }] });
    core.scriptReply({ pieces: ['Built.'] });
    await state.approvePlan(state.chat.plans[0]?.reply ?? -1, null);
    await expect.poll(() => state.pendingChange?.parts.map((p) => p.part)).toEqual(['side_pod']);
    expect(partsPointedAt(state)).toEqual(['side_pod']);
  });

  it('are the ones a waiting change only moves, too (F-111)', () => {
    const moved = { parts: [], meshes: [], places: [{ part: 'wheel' }, { part: 'wheel' }, { part: 'nose' }] };
    expect(partsPointedAt({ chat: { plans: [] }, pendingChange: moved } as unknown as CoreState)).toEqual(['nose', 'wheel']);
  });
});
