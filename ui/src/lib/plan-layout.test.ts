import { afterEach, describe, expect, it } from 'vitest';
import type { PlanInput, PlanTried } from './core';
import { setLocale } from './i18n/index.svelte';
import { isTyped, layoutDraft, layoutWithout, misfits, trialOf, withLayout } from './plan-layout';
import { withoutSize } from './plan-size';

afterEach(() => setLocale('en'));

const PLAN: PlanInput = {
  steps: ['Build'],
  components: [
    { part: 'motor', component: 'my-motor', at_mm: [{ expr: 'motor_x' }, 0, 22], turn_deg: [0, 90, 0], held_by: 'floor' },
    { part: 'battery', component: 'my-battery', space: 'bay' },
  ],
  spaces: [{ name: 'bay', from_mm: [-60, -25, 4], to_mm: [80, 25, 34] }],
  assertions: [{ id: 'apart', kind: 'no_collisions' }],
};

describe('the places on a plan card (F-204, F-407)', () => {
  it('stand in the fields as the plan writes them, and an edit that changes nothing leaves the plan', () => {
    const draft = layoutDraft(PLAN);
    expect(draft).toEqual({
      components: [
        { space: '', at: ['motor_x', '0', '22'], turn: ['0', '90', '0'], length: '' },
        { space: 'bay', at: ['0', '0', '0'], turn: ['0', '0', '0'], length: '' },
      ],
      spaces: [{ from: ['-60', '-25', '4'], to: ['80', '25', '34'] }],
    });
    expect(withLayout(PLAN, draft)).toEqual(PLAN);
    expect(withLayout({ steps: ['Build'], assertions: [] }, layoutDraft({ steps: ['Build'], assertions: [] }))).toEqual({ steps: ['Build'], assertions: [] });
  });

  it('go into the plan as numbers and expressions, and keep what holds the component', () => {
    const draft = layoutDraft(PLAN);
    draft.components[0]!.at = ['motor_x - 5', '0', '24,5'];
    draft.components[0]!.turn = ['0', '0', '0'];
    draft.components[1] = { space: '', at: ['0', '0', '0'], turn: ['0', '0', '90'], length: '' };
    draft.spaces[0]!.to = ['80', 'deck_w / 2', '34'];
    expect(withLayout(PLAN, draft)).toMatchObject({
      steps: ['Build'],
      components: [
        { part: 'motor', component: 'my-motor', at_mm: [{ expr: 'motor_x - 5' }, 0, 24.5], held_by: 'floor' },
        { part: 'battery', component: 'my-battery', at_mm: [0, 0, 0], turn_deg: [0, 0, 90] },
      ],
      spaces: [{ name: 'bay', from_mm: [-60, -25, 4], to_mm: [80, { expr: 'deck_w / 2' }, 34] }],
    });
    expect(withLayout(PLAN, draft).components![0]).not.toHaveProperty('turn_deg');
    expect(withLayout(PLAN, draft).components![1]).not.toHaveProperty('space');
  });

  it('keep how long a shock is there, and an empty field gives it its own length back (ACW-244)', () => {
    const shock = { part: 'shock', component: 'my-shock', at_mm: [0, 0, 20], length_mm: { expr: 'arm / 2' }, held_by: 'tower' };
    const plan: PlanInput = { ...PLAN, parameters: [{ name: 'arm', value: '180 mm' }], components: [shock] };
    const draft = layoutDraft(plan);
    expect(draft.components[0]!.length).toBe('arm / 2');
    expect(withLayout(plan, draft)).toEqual(plan);
    draft.components[0]!.at = ['5', '0', '20'];
    expect(withLayout(plan, draft).components).toEqual([{ ...shock, at_mm: [5, 0, 20] }]);
    draft.components[0]!.length = '92,5';
    expect(withLayout(plan, draft).components![0]).toMatchObject({ length_mm: 92.5 });
    draft.components[0]!.length = '';
    expect(isTyped(draft)).toBe(true);
    expect(withLayout(plan, draft).components![0]).not.toHaveProperty('length_mm');
    const taken = layoutWithout(layoutDraft(plan), 'arm', '180 mm');
    expect(taken.components[0]!.length).toBe('(180 mm) / 2');
    expect(withLayout(withoutSize(plan, 'arm'), taken).components).toEqual([{ ...shock, length_mm: { expr: '(180 mm) / 2' } }]);
  });

  it('wait while a field is empty', () => {
    const draft = layoutDraft(PLAN);
    expect(isTyped(draft)).toBe(true);
    draft.spaces[0]!.from = ['', '-25', '4'];
    expect(isTyped(draft)).toBe(false);
  });

  it('are tried without the steps and checks, which may be half typed', () => {
    const half: PlanInput = { ...PLAN, parameters: [{ name: 'motor_x', value: '4 mm' }], steps: [''], assertions: [{ id: 'long', kind: 'size', min_mm: null as unknown as number }] };
    const { components, spaces, parameters, steps, assertions } = trialOf(half);
    expect({ components, spaces, parameters }).toEqual({ components: half.components, spaces: half.spaces, parameters: half.parameters });
    expect([steps.every((step) => step.length >= 3), JSON.stringify(assertions)]).toEqual([true, expect.not.stringContaining('null')]);
  });

  it('say what does not fit, by the names the parts will have', () => {
    const side = (place: string) => ({ place, part: place, item: place, body: null, faces: [] });
    const tried: Omit<PlanTried, 'not_compared'> = {
      collisions: [
        { kind: 'overlap', a: side('motor'), b: side('battery'), volume_mm3: 1200, size_mm: [10, 12, 10], deep_mm: 9.5, at_mm: [0, 0, 0], remedy: null, shape: null },
      ],
      no_room: [{ place: 'battery', part: 'battery', space: 'bay', zone: null, sticks_out: true, out_mm: [[9.5, 9.5], [0, 0], [0, 0]], too_long: [{ axis: 0, needs_mm: 139, has_mm: 120 }], move_mm: null, fits_turned: false }],
    };
    expect(misfits(tried).map(({ status, label, detail }) => [status, label, detail])).toEqual([
      ['fail', '19.00 mm too long', 'Battery needs 139.00 mm along X, and bay has 120.00 mm.'],
      ['fail', expect.stringContaining('1,200 mm³'), expect.stringContaining('Motor and Battery')],
    ]);
    expect(misfits({ collisions: [], no_room: [] })).toEqual([]);
  });

  it('keep the number of a size that the user takes out', () => {
    const plan = { ...PLAN, parameters: [{ name: 'bay_l', value: '150 mm' }], spaces: [{ name: 'bay', from_mm: [0, 0, 0], to_mm: [{ expr: 'bay_l / 2' }, 25, 30] }] };
    const draft = layoutWithout(layoutDraft(plan), 'bay_l', '150 mm');
    expect(draft.spaces[0]!.to).toEqual(['(150 mm) / 2', '25', '30']);
    expect(withLayout(withoutSize(plan, 'bay_l'), draft).spaces).toEqual([{ name: 'bay', from_mm: [0, 0, 0], to_mm: [{ expr: '(150 mm) / 2' }, 25, 30] }]);
  });
});
