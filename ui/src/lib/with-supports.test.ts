import { afterEach, describe, expect, it } from 'vitest';
import { Actions } from './actions';
import { createMockCore } from './core/mock';
import { CoreState } from './core-state.svelte';
import { setLocale } from './i18n/index.svelte';
import { needsSupports, registerWithSupports, withSupportsId } from './with-supports';

async function hanging() {
  const core = createMockCore();
  const state = new CoreState(core);
  await state.start();
  await state.run('project_open', { folder: '/projects/gearbox' });
  const actions = new Actions();
  const part = state.parts[0]!.id;
  const checks = () => state.checks.find((one) => one.part === part)!;
  let remove = registerWithSupports(actions, state);
  const again = () => {
    remove();
    remove = registerWithSupports(actions, state);
  };
  return { core, state, actions, part, checks, again, id: withSupportsId(part) };
}

afterEach(() => setLocale('en'));

describe('a part the user prints with supports (F-900)', () => {
  it('is offered while something hangs over or starts in mid-air, and can be taken back', async () => {
    const { core, state, actions, part, checks, again, id } = await hanging();
    expect(actions.has(id)).toBe(false);
    core.checkAs(part, [{ check: 'min_wall', status: 'warn', value_mm: 0.6, limit_mm: 0.84, faces: ['a'] }]);
    await expect.poll(() => checks().worst).toBe('warn');
    // Supports make no wall thicker.
    expect(needsSupports(checks())).toBe(false);
    core.checkAs(part, [{ check: 'island', status: 'fail', count: 1, faces: ['a'] }]);
    await expect.poll(() => checks().worst).toBe('fail');
    again();
    expect(actions.get(id).label()).toBe('checks.withSupports');

    actions.run(id);
    await expect.poll(() => checks().worst).toBe('note');
    expect(checks()).toMatchObject({ with_supports: true, accepted: [{ check: 'island', reason: null, supports: true, whole_part: true }] });
    expect(needsSupports(checks())).toBe(false);
    expect(state.history.undo[0]).toMatch(/ prints with supports$/);
    again();
    expect([actions.get(id).label(), actions.get(id).title?.()]).toEqual(['checks.withdraw', 'checks.withSupports.backTitle']);

    setLocale('de');
    actions.run(id);
    await expect.poll(() => checks().worst).toBe('fail');
    expect(state.history.undo[0]).toMatch(/ wird wieder ohne Stützen gedruckt$/);
  });

  it('says nothing of a warning the user accepted by itself', async () => {
    const { core, state, part, checks } = await hanging();
    core.checkAs(part, [{ check: 'overhang', status: 'warn', angle_deg: 60, limit_deg: 45, faces: ['a'] }]);
    await expect.poll(() => needsSupports(checks())).toBe(true);
    await state.edit('accept_warning', { part, check: 'overhang', reason: 'It is short' }, 'Accept');
    await expect.poll(() => needsSupports(checks())).toBe(false);
    // The part prints with supports too: the reason stays theirs.
    await state.edit('print_with_supports', { part, supports: true }, 'Supports');
    await expect.poll(() => checks().with_supports).toBe(true);
    expect(checks().accepted).toEqual([{ check: 'overhang', reason: 'It is short', supports: true, whole_part: false }]);
  });
});
