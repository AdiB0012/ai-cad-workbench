// What Analyze mode shows and says (F-600, F-608).
import { afterEach, describe, expect, it } from 'vitest';
import { Actions } from './actions';
import { besideBy, comparedWith, overhangLimit, sides, subjectKey, subjectOf, subjectParts, toolNow } from './analyze';
import { registerAnalyzeActions, registerAnalyzeRows } from './analyze-actions';
import { comparedOf, partRow, resultsOf } from './analyze-results';
import { CoreState } from './core-state.svelte';
import { createMockCore } from './core/mock';
import { setLocale } from './i18n/index.svelte';
import { View } from './view.svelte';

/** A window on a mocked project in Analyze mode, with the actions of the mode. */
async function open(project: string) {
  const core = createMockCore();
  const state = new CoreState(core);
  await state.start();
  await state.run('project_open', { folder: `/projects/${project}` });
  const actions = new Actions();
  const view = new View();
  view.mode = 'analyze';
  registerAnalyzeActions(actions, state, view);
  registerAnalyzeRows(actions, state, view);
  return {
    core,
    state,
    actions,
    view,
    subject: () => subjectOf(state, view),
    results: () => resultsOf(state, view)!,
    select: (part: string) => state.selectTarget({ part: { part } }, false),
  };
}

/** Lets the assistant make `calls`, so that its change waits for the user. */
async function change({ core, state }: Awaited<ReturnType<typeof open>>, calls: [tool: string, input: unknown][]) {
  const call = (tool: string, input: unknown, i = 0) => ({ id: `${tool}${i}`, tool, input, state: 'ok' as const, code: null, detail: null });
  core.connectModel('Mock model');
  core.scriptReply({ pieces: ['A plan.'], calls: [call('submit_plan', { steps: ['Change it'], assertions: [{ id: 'a1', kind: 'checks_pass' }] })] });
  core.scriptReply({ pieces: ['Building.'], calls: calls.map(([tool, input], i) => call(tool, input, i)) });
  core.scriptReply({ pieces: ['Done.'] });
  await state.sendMessage('Change it');
  await expect.poll(() => state.chat.plans[0]?.state).toBe('proposed');
  await state.approvePlan(state.chat.plans[0]!.reply, null);
  await expect.poll(() => state.pendingChange).not.toBeNull();
}

afterEach(() => setLocale('en'));

describe('what Analyze mode speaks of', () => {
  it('is all parts, the part in view, or the two that Compare lays side by side', async () => {
    const { actions, view, state, subject, select } = await open('buggy');
    expect(subject()).toEqual({ kind: 'all' });
    expect(subjectParts(subject(), state.parts)).toHaveLength(10);
    await select('wheel');
    expect(subject()).toEqual({ kind: 'part', part: 'wheel' });
    // Compare starts with the part in view, and waits for a second.
    actions.run('analyze.compare');
    expect(subject()).toEqual({ kind: 'pair', a: 'wheel', b: null });
    expect(comparedOf(state, view)).toBeNull();
    actions.run('analyze.part.nose');
    expect(subject()).toEqual({ kind: 'pair', a: 'wheel', b: 'nose' });
    expect(subjectParts(subject(), state.parts)).toEqual(['wheel', 'nose']);
    expect([actions.get('analyze.part.wheel').pressed?.(), actions.get('analyze.part.nose').pressed?.(), actions.get('analyze.part.chassis').pressed?.()]).toEqual([true, true, false]);
    // Every other tool speaks of the part in view again.
    actions.run('analyze.mass');
    expect(subject()).toEqual({ kind: 'part', part: 'wheel' });
  });

  it('is nothing in a project without parts', async () => {
    const { actions, subject } = await open('empty');
    expect(subject()).toBeNull();
    expect([actions.isEnabled('analyze.mass'), actions.get('analyze.mass').why?.()]).toEqual([false, 'analyze.whyNoPart']);
  });

  it('goes back to all parts, from Compare too', async () => {
    const { actions, view, state, subject, select } = await open('buggy');
    await select('wheel');
    actions.run('analyze.compare');
    actions.run('analyze.all');
    await expect.poll(() => subject()).toEqual({ kind: 'all' });
    expect(toolNow(state, view)).toBe('mass');
    expect(state.selectedRefs).toEqual([]);
  });

  it('puts a third part in the place of the second, and lets go of one that is clicked again', () => {
    expect(comparedWith([null, null], 'a')).toEqual(['a', null]);
    expect(comparedWith(['a', null], 'b')).toEqual(['a', 'b']);
    expect(comparedWith(['a', 'b'], 'c')).toEqual(['a', 'c']);
    expect(comparedWith(['a', 'b'], 'a')).toEqual([null, 'b']);
    expect(comparedWith([null, 'b'], 'c')).toEqual(['c', 'b']);
    expect(comparedWith(['a', 'b'], 'b')).toEqual(['a', null]);
  });

  it('keeps the view while only the tool changes', () => {
    expect(subjectKey({ kind: 'pair', a: 'wheel', b: null })).toBe(subjectKey({ kind: 'part', part: 'wheel' }));
    expect(subjectKey({ kind: 'pair', a: 'wheel', b: 'nose' })).not.toBe(subjectKey({ kind: 'part', part: 'wheel' }));
    expect(subjectKey(null)).toBe(subjectKey({ kind: 'all' }));
  });
});

describe('two parts side by side', () => {
  it('stand clear of each other along X, in line and on the same ground', () => {
    const a = { min_mm: [-30, -20, 5], size_mm: [60, 40, 10] } as const;
    const b = { min_mm: [100, 0, -8], size_mm: [100, 10, 40] } as const;
    const by = besideBy(a, b);
    expect(by).toEqual([-50, -5, 13]);
    // A fifth of the wider one lies between them.
    expect(b.min_mm[0] + by[0] - (a.min_mm[0] + a.size_mm[0])).toBe(20);
    // Two small ones stand 10 mm apart.
    expect(besideBy({ min_mm: [0, 0, 0], size_mm: [8, 8, 8] }, { min_mm: [0, 0, 0], size_mm: [8, 8, 8] })[0]).toBe(18);
  });

  it('are only known once both are built', async () => {
    const { state } = await open('buggy');
    const pair = sides(state, { kind: 'pair', a: 'chassis', b: 'wheel' })!;
    expect(pair.map((box) => box.size_mm)).toEqual([state.analysis.parts[0]!.size_mm, state.analysis.parts.find((p) => p.part === 'wheel')!.size_mm]);
    expect(sides(state, { kind: 'pair', a: 'chassis', b: null })).toBeNull();
    expect(sides(state, { kind: 'all' })).toBeNull();
  });
});

describe('the mass', () => {
  it('of all parts is their sum, with what it takes for granted and how exact it is', async () => {
    const { state, results } = await open('buggy');
    expect(state.analysis.pieces).toBe(13);
    const all = results();
    expect(all).toMatchObject({ title: 'Mass', subtitle: 'All parts', why: null, lines: [['Printed pieces', '13']] });
    expect(all.main).toEqual(['All parts together', `≈ ${state.analysis.mass_g!.toFixed(1)} g`]);
    expect(all.assumes).toEqual([
      ['Material', 'PLA, 1.24 g/cm³'],
      ['Walls', '2 lines of 0.42 mm'],
      ['Infill', '15\u00a0%'],
      ['Left out', 'Supports and brim'],
    ]);
    expect(all.exact).toBe("An estimate. A slicer's answer for the same walls and infill lies within about ±15\u00a0% of it.");
    expect(all.notes).toEqual(['Printed parts only. Screws, bearings, a motor and other bought parts are not weighed.']);
  });

  it('of a part that stands in several places is given for one and for all of them', async () => {
    const { state, view, results, select } = await open('buggy');
    await select('wheel');
    const one = state.parts.find((p) => p.id === 'wheel')!.weight!.mass_g;
    expect(results().main).toEqual(['Mass', `≈ ${one.toFixed(1)} g`]);
    expect(results().lines[0]).toEqual(['All 4 pieces', `≈ ${(4 * one).toFixed(1)} g`]);
    expect(partRow(state, view, 'wheel').value).toBe(`≈ ${(4 * one).toFixed(1)} g`);
    // The battery is in the tray and not in the wheel.
    expect(results().notes).toEqual([]);
    await select('battery_tray');
    expect(results().notes).toHaveLength(1);
  });

  it('names each way to print once, with how many pieces print so', async () => {
    const { state, results } = await open('buggy');
    const wheel = state.parts.find((p) => p.id === 'wheel')!;
    wheel.weight = { ...wheel.weight!, material: 'TPU', density_g_per_cm3: 1.21, material_source: 'edited:tpu', infill_pct: 20 };
    expect(results().assumes).toEqual([
      ['PLA, 1.24 g/cm³', '2 walls of 0.42 mm, 15\u00a0% infill: 9 pieces'],
      ['TPU, 1.21 g/cm³, with your values', '2 walls of 0.42 mm, 20\u00a0% infill: 4 pieces'],
      ['Left out', 'Supports and brim'],
    ]);
  });

  it('says which parts are not in the sum, and why', async () => {
    const { state, view, results } = await open('buggy');
    const at = (part: string) => state.analysis.parts.find((p) => p.part === part)!;
    for (const [part, missing] of [['nose', 'waits'], ['wheel', 'waits'], ['chassis', 'refused']] as const) {
      Object.assign(at(part), { mass_g: null, missing });
      state.parts.find((p) => p.id === part)!.weight = null;
    }
    expect(results().notes.slice(0, 2)).toEqual([
      'Not in the sum: Nose and Wheel. Waits for its rebuild.',
      'Not in the sum: Chassis. Its target has no print settings, such as walls and infill.',
    ]);
    expect(partRow(state, view, 'nose')).toEqual({ value: '–', note: 'Waits for its rebuild', warns: false });
  });
});

describe('the centre of mass', () => {
  it('of all parts is where they stand, and of one part as modeled', async () => {
    const { state, actions, results, select } = await open('buggy');
    actions.run('analyze.centre');
    const at = state.analysis.centre_of_mass_mm!;
    expect(results().lines.slice(0, 3)).toEqual((['X', 'Y', 'Z'] as const).map((axis, i) => [axis, `${at[i]!.toFixed(1)} mm`.replace('-0.0', '0.0')]));
    expect(results().assumes[0]).toEqual(['Measured from', "The project's origin, parts where they stand"]);
    expect(results().exact).toBe('An estimate, since each mass is one (±15\u00a0%).');
    expect(results().notes[0]).toContain('a heavy one, such as a battery or a motor, moves the real centre');
    await select('wheel');
    expect(results().assumes[0]).toEqual(['Measured from', "The part's own origin, as modeled"]);
    expect(results().exact).toContain('about 3\u00a0%');
  });

  it('names the parts that stand nowhere yet', async () => {
    const { state, actions, results } = await open('buggy');
    actions.run('analyze.centre');
    state.analysis.adrift = ['nose', 'rear_wing'];
    expect(results().notes[0]).toBe('Not in this centre, since they are not placed yet: Nose and Rear wing.');
    state.analysis.centre_of_mass_mm = null;
    expect(results()).toMatchObject({ why: 'No placed part has a mass yet.', lines: [], assumes: [], exact: '' });
  });
});

describe('the overhang map', () => {
  it('gives the steepest overhang of the checks, beside the limit it is held against', async () => {
    const { core, state, view, actions, results, select } = await open('buggy');
    expect(overhangLimit(state)).toBe(45);
    core.checkAs('nose', [{ check: 'overhang', status: 'warn', faces: ['body.side[top]'], label: 'overhangAt', detail: '', angle_deg: 62.4, limit_deg: 45 } as never]);
    actions.run('analyze.overhang');
    await expect.poll(() => partRow(state, view, 'nose')).toEqual({ value: '62.4°', note: 'Needs support', warns: true });
    expect(results()).toMatchObject({ main: ['Steepest overhang', '62.4°'] });
    expect(results().lines).toEqual([['At', 'Nose'], ['Parts past the limit', '1 of 10']]);
    await select('nose');
    expect(results().lines).toEqual([['Support', 'needed']]);
    expect(results().assumes).toEqual([['Limit', '45° from the vertical'], ['Prints', 'as modeled']]);
    await select('wheel');
    expect(results().lines).toEqual([['Support', 'not needed']]);
  });
});

describe('Compare', () => {
  it('lays size, mass and checks of two parts side by side, and marks what differs', async () => {
    const { core, state, view, actions } = await open('buggy');
    core.checkAs('nose', [{ check: 'min_wall', status: 'warn', faces: [], label: 'wall', detail: '', value_mm: 0.6, limit_mm: 0.84 } as never]);
    actions.run('analyze.compare');
    actions.run('analyze.part.wheel');
    actions.run('analyze.part.nose');
    await expect.poll(() => comparedOf(state, view)?.rows.find((row) => row.label === 'Minimum wall')?.statuses).toEqual(['pass', 'warn']);
    const table = comparedOf(state, view)!;
    expect(table.names).toEqual(['Wheel', 'Nose']);
    const row = (label: string) => table.rows.find((r) => r.label === label)!;
    expect(row('Size').values[0]).toMatch(/^\d+\.\d\d × \d+\.\d\d × \d+\.\d\d mm$/);
    expect(row('Mass')).toMatchObject({ differs: true, statuses: null });
    expect(row('Material')).toMatchObject({ values: ['PLA, 1.24 g/cm³', 'PLA, 1.24 g/cm³'], differs: false });
    expect(row('Minimum wall').values[0]).toBe('Pass');
    expect(row('Minimum wall').differs).toBe(true);
    expect(table.exact).toBe("Sizes and volumes come from the exact shape. A mass is an estimate, within about ±15\u00a0% of a slicer's answer.");
  });

  it('marks no difference at a check that still runs', async () => {
    const { state, view, actions } = await open('buggy');
    actions.run('analyze.compare');
    actions.run('analyze.part.wheel');
    actions.run('analyze.part.nose');
    const overhangs = () => comparedOf(state, view)!.rows.find((row) => row.label === 'Overhangs')!;
    await expect.poll(() => comparedOf(state, view)?.rows.some((row) => row.label === 'Overhangs')).toBe(true);
    await expect.poll(() => overhangs().values).toEqual(['Pass', 'Pass']);
    state.checks = state.checks.map((c) => (c.part === 'nose' ? { ...c, state: 'checking', results: [], not_checked: [] } : c));
    expect(overhangs()).toMatchObject({ values: ['Pass', 'Checking…'], statuses: ['pass', null], differs: false });
  });

  it('shows a part before and after the change that waits, with the checks of both', async () => {
    const opened = await open('buggy');
    const { state, view, actions, subject, results } = opened;
    const body = state.parts.find((p) => p.id === 'nose')!.features.find((f) => f.kind === 'extrude')!;
    await change(opened, [['set_feature', { part: 'nose', id: body.id, set: { distance_mm: 55 } }]]);
    // Until the user looks at the change, the values are those of the model without it.
    expect(subject()).toEqual({ kind: 'all' });
    expect(results().notes.at(-1)).toBe('A change waits. These values are those of the model without it. Compare shows both.');
    actions.run('analyze.compare');
    expect([subject(), toolNow(state, view)]).toEqual([{ kind: 'change', part: 'nose' }, 'compare']);
    const table = comparedOf(state, view)!;
    expect(table.names).toEqual(['Before', 'After']);
    expect(table.rows[0]!.values[1]).toMatch(/× 55\.00 mm$/);
    expect(table.rows.find((row) => row.label === 'Mass')!.differs).toBe(true);
    await expect.poll(() => comparedOf(state, view)!.rows.find((row) => row.label === 'Overhangs')?.values).toEqual(['Pass', 'Pass']);
    expect(partRow(state, view, 'nose').value).toBe('Changed');
    // Two parts can be compared all the same.
    actions.run('analyze.twoParts');
    expect(subject()?.kind).not.toBe('change');
    // Once the change is gone, so is before and after.
    actions.run('analyze.review');
    await state.run('chat_reject');
    await expect.poll(() => subject()?.kind).not.toBe('change');
  });
});

describe('the buttons of Analyze mode', () => {
  it('open the mode with their tool, and strength says that it is to come', async () => {
    const { actions, view } = await open('buggy');
    view.mode = 'design';
    view.analyzeTab = 'assistant';
    view.planOpen = true;
    actions.run('analyze.overhang');
    expect([view.mode, view.analyzeTool, view.analyzeTab, view.planOpen]).toEqual(['analyze', 'overhang', 'results', false]);
    expect(actions.get('analyze.overhang').pressed?.()).toBe(true);
    expect(actions.isEnabled('analyze.strength')).toBe(false);
    expect(actions.get('analyze.strength').why?.()).toBe('analyze.strengthLater');
  });
});
