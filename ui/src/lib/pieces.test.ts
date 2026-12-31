import { beforeEach, describe, expect, it } from 'vitest';
import { Actions } from './actions';
import type { EditResult, PartView, PreviewView, SplitMeasure, ToolWarning } from './core';
import { CoreState } from './core-state.svelte';
import { createMockCore } from './core/mock';
import { t } from './i18n/index.svelte';
import { EditMenu } from './menu/edit-menu.svelte';
import { canMirror } from './menu/mirror';
import { allPieces, changesSplit, followPieces, inPieces, leftOut, listedParts, printedFor, wholeOf, wholeParts, whyNotSplit, withPieces } from './pieces';
import { registerPrintActions, registerPrintRows } from './print-actions';
import { partOnPlate, printGroups } from './print-prep';
import { registerExportActions } from './project-actions';
import { registerSplitActions, splitEntries } from './split-actions';
import { fitsOnce, splitLines } from './split-text';
import { View } from './view.svelte';
import { registerPartVisibility } from './visibility';

const part = (id: string, more: Partial<PartView> = {}) => ({ id, features: [], bought: false, ...more }) as unknown as PartView;
/** A floor in two pieces with a pin between them, as the core lists them, beside a lid. */
const floor = [
  part('floor', { printed_as: ['floor_1', 'floor_2'] }),
  part('floor_1', { piece: { of: 'floor', number: 1 } }),
  part('floor_2', { piece: { of: 'floor', number: 2 } }),
  part('floor_joint_1_2_pin', { piece: { of: 'floor' } }),
  part('lid'),
];

/** A window on the gearbox project, whose motor mount is `length` mm long, with the actions the pieces have. */
async function open(length = 486) {
  const core = createMockCore();
  const state = new CoreState(core);
  await state.start();
  await state.loadTools();
  await state.run('project_open', { folder: '/projects/gearbox' });
  const view = new View();
  const actions = new Actions();
  registerPrintActions(actions, state, view);
  const lengthen = (mm: number) =>
    state.edit('set_feature', { part: 'motor_mount', id: 'outline', set: { entities: [{ id: 'r', rect: { centre_mm: [0, 0], length_mm: mm, width_mm: 40 } }] } }, 'Lengthen');
  expect((await lengthen(length))?.ok).toBe(true);
  /** The actions of the parts as they are now, as the window registers them after each patch. */
  let removes: (() => void)[] = [];
  let seen: ReturnType<typeof followPieces> | null = null;
  const refresh = () => {
    removes.forEach((remove) => remove());
    removes = [
      registerSplitActions(actions, state, view, new EditMenu()),
      registerPrintRows(actions, state, view),
      ...state.parts.flatMap(({ id }) => [registerExportActions(actions, state, view, new EditMenu(), id), registerPartVisibility(actions, state, view, id)]),
    ];
    seen = followPieces(state, view, seen);
  };
  refresh();
  const run = async (id: string) => {
    const calls = core.calls.length;
    actions.run(id);
    await expect.poll(() => core.calls.length > calls && state.pending === 0 && view.splitting === null).toBe(true);
    refresh();
  };
  const select = async (id: string) => {
    await state.selectTarget({ part: { part: id } }, false);
    refresh();
  };
  return { core, state, view, actions, lengthen, refresh, run, select, ids: () => listedParts(state.parts).map(({ id }) => id) };
}

describe('the pieces of a part (F-803)', () => {
  it('stand below the part they make up, the numbered ones first', () => {
    const shuffled = [floor[3]!, floor[4]!, floor[2]!, floor[0]!, floor[1]!];
    expect(listedParts(shuffled).map(({ id }) => id)).toEqual(['lid', 'floor', 'floor_1', 'floor_2', 'floor_joint_1_2_pin']);
    expect(printedFor(shuffled, 'floor').map(({ id }) => id)).toEqual(['floor_1', 'floor_2', 'floor_joint_1_2_pin']);
    expect(withPieces(floor, 'lid')).toEqual(['lid']);
    expect(wholeParts(floor).map(({ id }) => id)).toEqual(['floor', 'lid']);
    expect(floor.filter(inPieces).map(({ id }) => id)).toEqual(['floor']);
    expect(['floor', 'floor_2', 'floor_joint_1_2_pin', 'lid'].map((id) => wholeOf(floor, id))).toEqual(['floor', 'floor', 'floor', 'lid']);
    // A piece without the part it is of is listed all the same.
    expect(listedParts([floor[1]!]).map(({ id }) => id)).toEqual(['floor_1']);
  });

  it('are not mirrored by themselves', () => {
    const features = [{ kind: 'text', suppressed: false }] as PartView['features'];
    expect(canMirror(part('lid', { features }))).toBe(true);
    expect(canMirror(part('floor_1', { features, piece: { of: 'floor', number: 1 } }))).toBe(false);
  });
});

describe('what the view draws of a split part', () => {
  const none = new Set<string>();
  const shown = new Set(['floor']);
  const out = (...args: Parameters<typeof leftOut>) => [...leftOut(...args)].sort();
  /** A waiting change of the fields of some parts. */
  const change = (parts: Record<string, Record<string, unknown>>) =>
    ({ parts: Object.entries(parts).map(([part, fields]) => ({ part, fields: Object.entries(fields).map(([field, after]) => ({ field, before: null, after })) })) }) as unknown as PreviewView;

  it('is the whole part or its pieces, and never both', () => {
    expect(out('design', floor, none, null)).toEqual(['floor_1', 'floor_2', 'floor_joint_1_2_pin']);
    expect(out('design', floor, shown, null)).toEqual(['floor', 'floor_joint_1_2_pin']);
    // A pin lies at its own origin: it shows while it is picked.
    expect(out('design', floor, shown, 'floor_joint_1_2_pin')).toEqual(['floor']);
  });

  it('is the whole part where parts stand in their places', () => {
    for (const mode of ['assemble', 'analyze'] as const) expect(out(mode, floor, shown, 'floor_1'), mode).toEqual(['floor_1', 'floor_2', 'floor_joint_1_2_pin']);
  });

  it('stays the whole part until a piece is drawn', () => {
    expect(out('design', floor, shown, null, null, new Set(['floor', 'lid']))).toEqual(['floor_1', 'floor_2', 'floor_joint_1_2_pin']);
    expect(out('design', floor, shown, null, null, new Set(['floor', 'floor_2']))).toEqual(['floor', 'floor_joint_1_2_pin']);
  });

  it('follows a change that waits and cuts the part', () => {
    const cut = change({ floor: { 'split.c1': 'X 243 mm' }, floor_3: { 'piece.of': 'floor', 'piece.number': 3 }, pin: { 'piece.of': 'floor' } });
    expect(changesSplit(cut)).toBe(true);
    expect(out('design', floor, none, null, cut)).toEqual(['floor', 'floor_joint_1_2_pin', 'pin']);
    // A first split has no pieces yet: the change draws them over the part.
    expect(out('design', [part('floor')], none, null, cut)).toEqual(['pin']);
    expect(out('assemble', [part('floor')], none, null, cut)).toEqual(['floor_3', 'pin']);
    expect([...allPieces(floor, cut)].sort()).toEqual(['floor_1', 'floor_2', 'floor_3', 'floor_joint_1_2_pin', 'pin']);
    // One that puts it together again shows it whole.
    expect(out('design', floor, shown, null, change({ floor: { 'split.c1': null } }))).toEqual(['floor_1', 'floor_2', 'floor_joint_1_2_pin']);
    expect(changesSplit(change({ floor: { name: 'Floor' } }))).toBe(false);
  });
});

describe('the split of a part that is too big', () => {
  let window: Awaited<ReturnType<typeof open>>;
  beforeEach(async () => {
    window = await open();
  });

  it('is one click, shows the pieces, and goes back with another', async () => {
    const { core, state, view, actions, run, ids, select } = window;
    expect(whyNotSplit(state, 'motor_mount')).toBeNull();
    expect(actions.get('split.run.motor_mount').label()).toBe('split.run');
    expect(actions.has('split.run.spur_gear')).toBe(false);
    await run('split.run.motor_mount');
    expect(core.calls.filter(({ command }) => command === 'edit_call').at(-1)?.args).toMatchObject({ tool: 'split_part', input: { part: 'motor_mount' }, label: 'Split Motor mount into pieces' });
    expect(ids().slice(0, 4)).toEqual(['motor_mount', 'motor_mount_1', 'motor_mount_2', 'motor_mount_joint_1_2_pin']);
    expect([...view.inPieces]).toEqual(['motor_mount']);

    // A click on the whole part shows it whole, one on a piece the pieces.
    await select('motor_mount');
    expect([...view.inPieces]).toEqual([]);
    await select('motor_mount_2');
    expect([...view.inPieces]).toEqual(['motor_mount']);
    actions.run('split.show.motor_mount');
    await expect.poll(() => state.partInView?.id).toBe('motor_mount');
    expect(actions.get('split.show.motor_mount').pressed?.()).toBe(false);

    await run('split.whole.motor_mount');
    expect(ids().some((id) => id.startsWith('motor_mount_'))).toBe(false);
    expect(state.parts.some(inPieces)).toBe(false);
    await run('split.run.motor_mount');
    await state.undo();
    expect(state.parts.some(inPieces)).toBe(false);
  });

  it('says why it is no use', async () => {
    const { state, lengthen, run } = window;
    expect(whyNotSplit(state, 'spur_gear')).toBe('split.whyFits');
    await run('split.run.motor_mount');
    // Both pieces fit, and so say the pieces and the pin.
    for (const id of ['motor_mount', 'motor_mount_1', 'motor_mount_joint_1_2_pin']) expect(whyNotSplit(state, id), id).toBe('split.whyDone');
    // The pieces follow the part, and then one is too big.
    await lengthen(600);
    expect(whyNotSplit(state, 'motor_mount_1')).toBeNull();
    const checks = state.checks;
    state.checks = [];
    expect(whyNotSplit(state, 'motor_mount')).toBe('split.whyChecking');
    expect(whyNotSplit(state, 'spur_gear')).toBe('split.whyChecking');
    state.checks = checks;
    state.parts = state.parts.map((one) => (one.id === 'spur_gear' ? { ...one, made_for: null } : { ...one, bought: true }));
    expect(whyNotSplit(state, 'spur_gear')).toBe('split.whyNoTarget');
    expect(whyNotSplit(state, 'motor_mount')).toBe('split.whyNotMade');
  });

  it('leaves the plate to a part that only has to lie another way', async () => {
    const { state } = window;
    const turned = state.checks.map((row) => ({ ...row, orientation: { ...row.orientation, ways: [{ fits: true }] } })) as unknown as typeof state.checks;
    state.checks = turned;
    expect(whyNotSplit(state, 'motor_mount')).toBe('split.whyTurn');
  });

  it('puts the pieces on the plate in place of the part', async () => {
    const { state, view, actions, run, select } = window;
    view.mode = 'print';
    await select('motor_mount');
    expect(actions.isEnabled('prep.split')).toBe(true);
    await run('prep.split');
    expect(printGroups(state.parts).flatMap(({ parts }) => parts.map(({ id }) => id))).not.toContain('motor_mount');
    expect(partOnPlate(state, view)?.id).toBe('motor_mount_1');
    expect(actions.get('prep.split').why?.()).toBe('split.whyDone');
    for (const id of ['export.slicer', 'slicer.open', 'print.record']) {
      expect(actions.get(`${id}.motor_mount`).why?.(), id).toBe('split.whyPieces');
      expect(actions.isEnabled(`${id}.motor_mount_1`), id).toBe(true);
    }
    // Its STEP file holds the whole part as ever.
    expect(actions.isEnabled('export.step.motor_mount')).toBe(true);
  });

  it('hides and shows the part with its pieces', async () => {
    const { view, actions, run } = window;
    await run('split.run.motor_mount');
    actions.run('part.eye.motor_mount');
    expect([...view.hidden].sort()).toEqual(['motor_mount', 'motor_mount_1', 'motor_mount_2', 'motor_mount_joint_1_2_pin']);
    actions.run('part.eye.motor_mount');
    expect(view.hidden.size).toBe(0);
    view.inPieces.clear();
    actions.run('part.only.motor_mount_2');
    expect(view.hidden.has('motor_mount_2')).toBe(false);
    expect(view.hidden.has('motor_mount_1')).toBe(true);
    expect([...view.inPieces]).toEqual(['motor_mount']);
  });

  it('is in the right-click menu of the part, not of its pieces', async () => {
    const { state, actions, run, select } = window;
    await select('spur_gear');
    expect(splitEntries(actions, state)).toEqual([]);
    await select('motor_mount');
    expect(splitEntries(actions, state)).toEqual(['split.run.motor_mount', 'split.cuts.motor_mount']);
    await run('split.run.motor_mount');
    expect(splitEntries(actions, state)).toEqual(['split.run.motor_mount', 'split.cuts.motor_mount', 'split.whole.motor_mount', 'split.show.motor_mount']);
    await select('motor_mount_1');
    expect(splitEntries(actions, state)).toEqual([]);
  });

  it('waits while the assistant works or a change waits', async () => {
    const { state, actions } = window;
    state.pendingChange = { parts: [] } as unknown as PreviewView;
    expect(actions.get('split.run.motor_mount').why?.()).toBe('design.waiting');
    state.pendingChange = null;
    state.tools = [];
    expect(actions.get('split.run.motor_mount').why?.()).toBe('split.whyNoTool');
  });
});

describe('what a split did, in words', () => {
  it('counts the pieces and names the joints, what to buy and what to print', () => {
    const measure: SplitMeasure = {
      part: 'floor',
      pieces: [1, 2].map((number) => ({ part: `floor_${number}`, number, fits: true })),
      cuts: [{ id: 'c1', across: 'X', at_mm: 243 }],
      joints: [{ cut: 'c1', between: ['floor_1', 'floor_2'], kind: 'pins', count: 4 }],
      buy: [{ what: 'screw', size: 'M3x10', count: 2 }],
      print: [{ part: 'floor_joint_1_2_pin', count: 4 }],
    };
    expect(splitLines(measure)).toEqual([
      'It prints in 2 pieces now.',
      'Floor 1 and Floor 2: Alignment pins (×4)',
      'To buy: 2 × M3x10 socket head screw.',
      'To print as well: 4 × Floor joint 1 2 pin.',
    ]);
    // The project tree lists the pins below.
    expect(splitLines(measure, true)).toEqual(splitLines(measure).slice(0, -1));
    expect(splitLines({ part: 'floor', pieces: [], cuts: [], joints: [] })).toEqual([t('split.doneWhole')]);
    expect(splitLines({ ...measure, joints: [{ cut: 'c1', between: ['floor_1', 'floor_2'], kind: 'lap', count: 1 }], buy: [], print: [] })[1]).toBe('Floor 1 and Floor 2: Lap joint');
  });

  it('says once that the fits are not calibrated, and keeps the other notes', () => {
    const warnings = ['FIT_UNCALIBRATED', 'JOINT_REPLACED', 'FIT_UNCALIBRATED'].map((code, i): ToolWarning => ({ code, feature: `f${i}` }));
    const answer: EditResult = { ok: true, measure: {}, warnings, affected: [], rebuilt: [], moves: [], error: null };
    expect(fitsOnce(answer).warnings).toEqual(warnings.slice(0, 2));
  });
});
