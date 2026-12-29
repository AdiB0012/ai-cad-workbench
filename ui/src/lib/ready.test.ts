import { describe, expect, it } from 'vitest';
import type { EditResult, InputValue } from './core';
import { CoreState } from './core-state.svelte';
import { createMockCore } from './core/mock';
import recorded from './core/mock-ready.json';
import de from './i18n/de.json';
import en from './i18n/en.json';
import { fieldKey, freeName, isAngle, numberText, READY_PARTS, readyCall, readyForm, readyPicture, sliderOf, valuesOf, withAnswer, wordKey, type ReadyForm } from './ready';

/** What the core answers for each form as it starts, as a test of the core keeps it. */
const FORMS = (recorded as unknown as { form: ReadyForm }[]).map(({ form }) => form);

async function open(project = 'workshop') {
  const state = new CoreState(createMockCore());
  await state.start();
  await state.run('project_open', { folder: `/projects/${project}` });
  return {
    state,
    form: async (ready_part: string, values: Record<string, InputValue> = {}) => (await state.read('find_ready_parts', { ready_part, values }))!,
  };
}

describe('what the gallery shows of the core (ACW-150)', () => {
  it('has a card with a picture for every ready-made part, in the order of the core', () => {
    expect([...new Set(FORMS.map((form) => form.id))]).toEqual([...READY_PARTS]);
    for (const id of READY_PARTS) expect(readyPicture(id), id).toBeTruthy();
  });

  it('words every field and every choice in both languages', () => {
    for (const { id, fields } of FORMS) {
      for (const key of [`ready.${id}`, `ready.${id}.about`, ...fields.map((field) => fieldKey(id, field.id))]) {
        expect(en, key).toHaveProperty([key]);
        expect(de, key).toHaveProperty([key]);
      }
      // A size such as M3 and a number stand for themselves. A component, a part and a steering have their own names.
      const words = fields.flatMap((field) => field.options ?? []).filter((word) => /^[a-z]+$/.test(word) && !['wheel', 'steering'].includes(word));
      for (const word of words) expect(wordKey(word), word).not.toBeNull();
    }
  });
});

describe('the answers', () => {
  const [servo] = FORMS.filter((form) => form.id === 'servo_mount');

  it('go to the core as the tools take them, without those the form starts with', () => {
    const typed = { servo: 'hitec-hs-422', wall: '4,5', lift: 'servo_drop', foot: '30 mm', ears: ' ' };
    expect(valuesOf(typed, servo!, ['servo_drop'])).toEqual({
      servo: 'hitec-hs-422',
      wall: 4.5,
      lift: { expr: 'servo_drop' },
      foot: { expr: '30 mm' },
    });
    expect(readyCall('servo_mount', { part: 'front' }, { wall: 4 }, 'de')).toEqual({
      tool: 'add_ready_part',
      input: { ready_part: 'servo_mount', part: 'front', values: { wall: 4 }, language: 'de' },
    });
  });

  it('lose the measured sizes with another servo, and keep the rest', () => {
    const theirs = new Set(['ears', 'holes_x']);
    const typed = { ears: '55', holes_x: '49', wall: '5' };
    expect(withAnswer(typed, 'servo_mount', 'servo', 'other', theirs)).toEqual({ wall: '5', servo: 'other' });
    expect(withAnswer(typed, 'servo_mount', 'ear_screw', 'M2', theirs)).toEqual({ ...typed, ear_screw: 'M2' });
    // The steering gives the arm of an upright, and the ball joint does not.
    const arm = { arm: '30' };
    expect(withAnswer(arm, 'front_upright', 'joint', 'other', new Set(['arm']))).toEqual({ arm: '30', joint: 'other' });
    expect(withAnswer(arm, 'front_upright', 'steering', 'none', new Set(['arm']))).toEqual({ steering: 'none' });
    // The cup of an axle has nothing to do with the ball joint.
    const axle = { cup_d: '13.5', cup_y: '4' };
    expect(withAnswer(axle, 'rear_upright', 'joint', 'other', new Set(['cup_d', 'cup_y']))).toEqual({ ...axle, joint: 'other' });
  });

  it('move on whole steps, whatever a bound is worked out to', () => {
    const field = (range_mm: [number, number], step_mm: number) => ({ id: 'ears', about: '', value: '', value_mm: range_mm[0], range_mm, step_mm });
    expect(sliderOf(field([49.6, 80.6], 0.5))).toEqual({ min: 50, max: 80.5, step: 0.5 });
    expect(sliderOf(field([5.5, 19.8], 0.1))).toEqual({ min: 5.5, max: 19.8, step: 0.1 });
    const angle = { id: 'angle', about: '', value: '', value_deg: 15.344623, range_deg: [-20.9, 35] as [number, number], step_deg: 0.5 };
    expect([sliderOf(angle), numberText(angle), isAngle(angle)]).toEqual([{ min: -20.5, max: 35, step: 0.5 }, '15.345', true]);
    // Nothing to slide between.
    expect(sliderOf(field([3.1, 3.4], 0.5))).toBeNull();
    expect(sliderOf({ id: 'screw', about: '', value: 'M3', options: ['M3'] })).toBeNull();
  });

  it('start with a name no part has', () => {
    const taken = ['Wheel', 'Wheel 2'];
    expect(freeName('Tyre', (name) => taken.includes(name))).toBe('Tyre');
    expect(freeName('Wheel', (name) => taken.includes(name))).toBe('Wheel 3');
  });
});

describe('the mocked core', () => {
  it.each(READY_PARTS.map((id) => [id]))('makes a %s, in one step that undo takes back', async (id) => {
    const { state } = await open();
    const before = state.parts.length;
    const { tool, input } = readyCall(id, { part: 'made', name: 'Mine' }, {}, 'en');
    const result = (await state.edit(tool, input, 'Mine')) as EditResult;
    expect(result.error).toBeNull();
    const made = state.parts.find((part) => part.id === 'made')!;
    expect([made.name, made.features.length > 1, made.features.every((feature) => feature.intent !== null)]).toEqual(['Mine', true, true]);
    await state.undo();
    expect(state.parts).toHaveLength(before);
  });

  it('refuses what the core refuses, with the reason in words', async () => {
    const { form } = await open();
    const { error } = await form('bearing_block', { axis_h: 200 });
    expect([error?.field, error?.why]).toEqual(['values.axis_h', { kind: 'out_of_range', least: '11', most: '80' }]);
    expect((await form('bearing_block', { screw: 'M9' })).error?.why).toEqual({ kind: 'not_a_choice', choices: ['M3', 'M4'] });
  });

  it('puts a tyre on the wheel of the project', async () => {
    const { state, form } = await open();
    expect(readyForm((await form('tyre')).measure)?.fields[0]).toMatchObject({ value: 'none', options: ['none'] });
    const { tool, input } = readyCall('wheel', { part: 'front_wheel' }, {}, 'en');
    await state.edit(tool, input, 'Wheel');
    const [wheel, rim] = readyForm((await form('tyre')).measure)!.fields;
    expect([wheel?.value, wheel?.options, rim?.value, rim?.known]).toEqual(['front_wheel', ['front_wheel', 'none'], 'front_wheel_rim_d', true]);
  });
});
