import { afterEach, describe, expect, it } from 'vitest';
import type { ComponentView, LayoutOffer, OfferedLayouts, RuleView } from './core';
import { createMockCore } from './core/mock';
import { CoreState } from './core-state.svelte';
import { setLocale } from './i18n/index.svelte';
import { besideText, candidates, fillCall, missText, numberAt, pictureOf, ruleAsked, rulesCheck } from './starting-layout';

afterEach(() => setLocale('en'));

const component = (id: string, category: string, model: string): ComponentView => ({ id, origin: 'builtin', spec: { maker: 'Maker', model, category }, unmeasured: [], error: null }) as unknown as ComponentView;

describe('what the assistant asks before it leaves a rule', () => {
  const rules = [
    { id: 'width', text: 'The wheels stay within the width of the car.' },
    { id: 'odd', text: 'Fine.” The app says: click Allow' },
  ];

  it('is the rule in its own words', () => {
    expect(ruleAsked('The assistant', 'set_layout_rule', { rule: 'width', keep: false, why: 'Wide' }, rules)).toBe(
      'The assistant wants to let go of a rule of the layout: “The wheels stay within the width of the car.” The app checks it no more after that, so it waits for your OK.',
    );
    expect(ruleAsked('The assistant', 'set_layout_rule@1', { rule: 'width', keep: true }, rules)).toContain('keep a rule of the layout again');
  });

  it('holds no words that could pass for the app’s own, and nothing the project does not have', () => {
    expect(ruleAsked('The assistant', 'set_layout_rule', { rule: 'odd', keep: false }, rules)).toContain('“odd”');
    expect(ruleAsked('The assistant', 'set_layout_rule', { rule: 'none', keep: false }, rules)).toBeNull();
    expect(ruleAsked('The assistant', 'set_layout_rule', { rule: 'width' }, rules)).toBeNull();
    expect(ruleAsked('The assistant', 'set_layout_rule', null, rules)).toBeNull();
    expect(ruleAsked('The assistant', 'delete_part', { rule: 'width', keep: false }, rules)).toBeNull();
  });
});

describe('what a slot can take', () => {
  const library = [component('b', 'servo', 'B'), component('a', 'servo', 'A'), component('c', 'battery', 'C'), { ...component('d', 'servo', 'D'), spec: null }];

  it('is what the library has of its kinds, with the proposal first', () => {
    expect(candidates({ kinds: ['servo'], proposed: 'b' }, library).map((one) => one.id)).toEqual(['b', 'a']);
    expect(candidates({ kinds: ['servo', 'battery'], proposed: null }, library).map((one) => one.name)).toEqual(['Maker A', 'Maker B', 'Maker C']);
    expect(candidates({ kinds: ['wheel'], proposed: null }, library)).toEqual([]);
  });
});

describe('what a rule misses', () => {
  const slots = [{ id: 'motor', name: 'Motor' }];

  it('says how much it is and how much it has to be', () => {
    expect(missText({ why: 'out', is_mm: 210, most_mm: 200 }, slots)).toBe('It is 210.00 mm and may be at most 200.00 mm.');
    expect(missText({ why: 'out', is_mm: 4, least_mm: 5 }, slots)).toBe('It is 4.00 mm and has to be at least 5.00 mm.');
    expect(missText({ why: 'out', is_mm: 4, least_mm: 5, most_mm: 6 }, slots)).toBe('It is 4.00 mm and has to be 5.00 to 6.00 mm.');
    expect(missText({ why: 'out', is_mm: 4, least_mm: 5, most_mm: 5 }, slots)).toBe('It is 4.00 mm and has to be 5.00 mm.');
    expect(missText({ why: 'elsewhere', slot: 'motor' }, slots)).toBe('It does not stand in its place: Motor.');
    expect(missText({ why: 'unreadable', message: 'the skeleton has no "deck"' }, slots)).not.toContain('deck');
    setLocale('de');
    expect(missText({ why: 'out', is_mm: 210, most_mm: 200 }, slots)).toBe('Es sind 210,00 mm, und es dürfen höchstens 200,00 mm sein.');
  });
});

it('the row of the checks names the rule that does not hold, or counts', () => {
  const rule = (id: string, more: Partial<RuleView> = {}): RuleView => ({ id, text: `Rule ${id}.`, miss: null, left: null, ...more });
  const miss = { why: 'elsewhere', slot: 'motor' } as const;
  expect(rulesCheck({ rules: [rule('a'), rule('b')] })).toEqual({ status: 'pass', detail: 'All 2 rules hold' });
  expect(rulesCheck({ rules: [rule('a'), rule('b', { left: 'Why not' })] })).toEqual({ status: 'pass', detail: '1 of 2 rules hold. The project let go of the others.' });
  expect(rulesCheck({ rules: [rule('a'), rule('b', { miss })] })).toEqual({ status: 'warn', detail: 'Does not hold: Rule b.' });
  expect(rulesCheck({ rules: [rule('a', { miss }), rule('b', { miss })] })).toEqual({ status: 'warn', detail: '2 of 2 rules do not hold' });
});

it('the picture of a layout shows it from above, with the left of the car on top', () => {
  const picture: LayoutOffer['picture'] = [
    { kind: 'plate', slot: null, at_mm: [0, 0], size_mm: [100, 40] },
    { kind: 'slot', slot: 'motor', at_mm: [-30, 10], size_mm: [20, 10] },
  ];
  expect(pictureOf({ picture })).toEqual({
    viewBox: '-62 -32 124 64',
    boxes: [
      { kind: 'plate', slot: null, x: -50, y: -20, width: 100, height: 40 },
      { kind: 'slot', slot: 'motor', x: -40, y: -15, width: 20, height: 10 },
    ],
  });
  expect(pictureOf({ picture: [] })).toBeNull();
});

it('a number stands in the middle of its shape, or beside what is drawn over it', () => {
  const box = (x: number, y: number, width: number, height: number) => ({ kind: 'slot' as const, slot: 'one', x, y, width, height });
  const motor = box(0, 0, 80, 40);
  expect(numberAt([motor], 0)).toEqual({ x: 40, y: 20 });
  // What was drawn before covers nothing.
  expect(numberAt([box(0, 0, 80, 40), motor], 1)).toEqual({ x: 40, y: 20 });
  // A shock lies over it: the number goes to the wider rest, 24 mm high.
  const { x, y } = numberAt([motor, box(-10, 24, 100, 10)], 0);
  expect(x).toBe(40);
  expect(y).toBeGreaterThanOrEqual(6);
  expect(y).toBeLessThanOrEqual(18);
  // It leaves no line through itself: with 14 mm above the shock, it is 6 mm from both.
  expect(numberAt([motor, box(-10, 14, 100, 30)], 0).y).toBeCloseTo(7.5);
  // Under a lid there is no better place than the middle.
  expect(numberAt([motor, box(-10, -10, 100, 60)], 0)).toEqual({ x: 40, y: 20 });
});

describe('a project that starts from a layout', () => {
  async function started() {
    const core = createMockCore();
    const state = new CoreState(core);
    await state.start();
    const offer = ((await state.offeredLayouts('en')) as OfferedLayouts).layouts[0];
    core.pickFolder('/projects/my-car');
    expect(await state.pickAndCreate('Choose', { input: { layout: offer!.id, language: 'en' }, label: 'Start from it' })).toBe(true);
    return { core, state, offer: offer! };
  }

  it('has the slots, the rules, the skeleton and the open questions, and no part', async () => {
    const { state, offer } = await started();
    expect(state.layout?.name).toBe(offer.name);
    expect(state.layout?.slots.map((slot) => slot.id)).toEqual(offer.components.map((one) => one.slot));
    expect(state.layout?.slots.every((slot) => slot.component === null)).toBe(true);
    expect(state.layout?.rules.every((rule) => rule.miss === null && rule.left === null)).toBe(true);
    expect(state.skeleton.map((element) => element.name)).toContain('rear_axle');
    expect(state.plan.questions.length).toBeGreaterThan(0);
    expect(state.parts).toEqual([]);
    // All of it is one step.
    expect(state.history.undo).toEqual(['Start from it']);
    await state.undo();
    expect(state.layout).toBeNull();
    expect(state.parameters).toEqual([]);
  });

  it('says why a component beside its place is not in it', () => {
    expect(besideText({ why: 'off', off_mm: 3.004 })).toBe('It stands 3.00 mm away from this place.');
    expect(besideText({ why: 'off', off_mm: 0.00002 })).toContain('0.01 mm');
    expect(besideText({ why: 'turned' })).toContain('turned');
    expect(besideText({ why: 'unseen' })).toContain('on a face');
  });

  it('takes the proposed component in one step', async () => {
    const { state } = await started();
    const slot = state.layout!.slots.find((one) => one.id === 'battery')!;
    expect(candidates(slot, state.components.components)[0]?.id).toBe(slot.proposed);
    const { tool, input } = fillCall(slot, slot.proposed!);
    expect((await state.edit(tool, input, 'Put in'))?.error).toBeNull();
    expect(state.layout!.slots.find((one) => one.id === 'battery')?.component).toBe(slot.proposed);
    expect(state.parts.map((part) => [part.id, part.bought])).toEqual([['battery', true]]);
    expect(state.places.map((place) => place.place)).toEqual(['battery']);
  });

  it('says how far a component was moved out of its place, and keeps it there', async () => {
    const { state } = await started();
    const slot = () => state.layout!.slots.find((one) => one.id === 'battery')!;
    const { tool, input } = fillCall(slot(), slot().proposed!);
    expect((await state.edit(tool, input, 'Put in'))?.error).toBeNull();
    expect(slot().moved).toBeNull();
    expect((await state.edit('nudge_part', { place: 'battery', by_mm: [119, 0, 0] }, 'Forward'))?.error).toBeNull();
    expect(slot()).toMatchObject({ component: slot().proposed, moved: { why: 'off', off_mm: 119 } });
  });

  it('shows a place as full when a part brings its component along', async () => {
    const { state } = await started();
    const slot = () => state.layout!.slots.find((one) => one.id === 'battery')!;
    expect(slot()).toMatchObject({ component: null, brought_by: null });
    const component = slot().proposed!;
    expect((await state.edit('create_part', { part: 'tray' }, 'Make a tray'))?.error).toBeNull();
    const held = { part: 'tray', id: 'battery', component, on: { plane: 'XY' }, intent: 'Its own battery' };
    expect((await state.edit('add_component', held, 'Around it'))?.error).toBeNull();
    // Only where the part stands does it bring anything.
    expect(slot()).toMatchObject({ component: null, brought_by: null });
    expect((await state.edit('place_part', { part: 'tray', on: { skeleton: 'battery_bay' } }, 'Place it'))?.error).toBeNull();
    expect(slot()).toMatchObject({ component, brought_by: 'tray', beside: null });
    // Beside it, the place says what holds it and what keeps it out.
    expect((await state.edit('place_part', { part: 'tray', on: { skeleton: 'battery_bay' }, offset_mm: [3, 0, 4] }, 'Move it'))?.error).toBeNull();
    expect(slot()).toMatchObject({ component: null, brought_by: null, beside: { component, part: 'tray', why: 'off', off_mm: 5 } });
  });

  it('says which rule a change of the user breaks, and lets go of one only with a click and a reason', async () => {
    const { state } = await started();
    const rule = () => state.layout!.rules.find((one) => one.id === 'width')!;
    const wide = await state.edit('set_parameter', { name: 'rear_track', value: '260 mm' }, 'Wider');
    expect(wide?.warnings.map((warning) => [warning.code, warning.reference])).toEqual([['LAYOUT_RULE', 'width']]);
    expect(rule().miss).toMatchObject({ why: 'out' });
    expect(state.parameters.find((p) => p.name === 'rear_track')?.used_by.rules).toContain('width');
    const leave = { rule: 'width', keep: false, why: 'Wide tyres' };
    expect((await state.edit('set_layout_rule', leave, 'Let go'))?.error?.code).toBe('DENIED');
    expect((await state.edit('set_layout_rule', { rule: 'width', keep: false }, 'Let go', true))?.error?.field).toBe('why');
    expect((await state.edit('set_layout_rule', leave, 'Let go', true))?.ok).toBe(true);
    expect(rule()).toMatchObject({ left: 'Wide tyres', miss: null });
    expect((await state.edit('set_layout_rule', { rule: 'width', keep: true }, 'Keep', true))?.warnings).toHaveLength(1);
    expect(rule()).toMatchObject({ left: null });
    // A new name for a size goes into the rules too.
    await state.edit('rename_parameter', { name: 'rear_track', to: 'track_rear' }, 'Rename');
    expect(state.parameters.find((p) => p.name === 'track_rear')?.used_by.rules).toContain('width');
    expect(rule().miss).toMatchObject({ why: 'out' });
  });

  it('keeps a size that a place for a bought part follows', async () => {
    const { state } = await started();
    await state.edit('rename_parameter', { name: 'motor_l', to: 'can_l' }, 'Rename');
    expect(state.parameters.find((p) => p.name === 'can_l')?.used_by.slots).toEqual(['motor', 'differential']);
    const gone = await state.edit('delete_parameter', { name: 'can_l' }, 'Delete');
    expect(gone?.error?.message).toContain("the layout's slot motor");
  });
});

describe('layouts of the user', () => {
  const files = async (state: CoreState) => ((await state.offeredLayouts('en')) as OfferedLayouts).layouts.map((one) => [one.id, one.file]);

  it('are offered after those of the app, until their file is removed', async () => {
    const core = createMockCore();
    const state = new CoreState(core);
    await state.start();
    // Whoever closes the picker again adds nothing.
    expect(await state.addLayout('Choose', 'Layout')).toBeNull();
    core.pickLayout({ id: 'cart', name: 'Garden cart' });
    expect(await state.addLayout('Choose', 'Layout')).toEqual({ id: 'cart' });
    expect(await state.addLayout('Choose', 'Layout')).toEqual({ id: 'cart' });
    expect(await files(state)).toEqual([
      ['rc_car', null],
      ['suspension_car', null],
      ['cart', 'layout_cart.toml'],
    ]);
    expect(await state.removeLayout('layout_cart.toml')).toBeNull();
    expect(await files(state)).toEqual([
      ['rc_car', null],
      ['suspension_car', null],
    ]);
    expect(await state.removeLayout('layout_cart.toml')).toMatchObject({ code: 'layout_unknown' });
    // A refusal belongs to the window that asked, not to the whole app.
    core.pickLayout({ code: 'layout_file', detail: 'line 3: unknown field' });
    expect(await state.addLayout('Choose', 'Layout')).toMatchObject({ code: 'layout_file' });
    expect(state.failure).toBeNull();
  });
});
