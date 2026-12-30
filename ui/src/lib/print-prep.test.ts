import { afterEach, describe, expect, it } from 'vitest';
import { Actions } from './actions';
import type { FitRow, MadeFor, OnPlate, PartChecks, PartMesh, PrintView } from './core';
import { CoreState } from './core-state.svelte';
import { createMockCore } from './core/mock';
import { setLocale, t } from './i18n/index.svelte';
import { registerPlateActions } from './plate-actions';
import { registerPrintActions, registerPrintRows } from './print-actions';
import { fitTable, needOf, partOnPlate, partShown, plateOf, printGroups, printRecords, rowNote, rowStatus, standingOf, standingText, whyOffPlate } from './print-prep';
import { View } from './view.svelte';

/** A window on a mocked project, with the actions of Print prep. */
async function open(project: string) {
  const core = createMockCore();
  const state = new CoreState(core);
  await state.start();
  await state.run('project_open', { folder: `/projects/${project}` });
  const actions = new Actions();
  const view = new View();
  registerPrintActions(actions, state, view);
  registerPlateActions(actions, state, view);
  registerPrintRows(actions, state, view);
  return {
    core,
    state,
    actions,
    view,
    part: (id: string) => state.parts.find((p) => p.id === id)!,
    groups: () => printGroups(state.parts).map((g) => [g.need, g.parts.map((p) => p.id)]),
  };
}

const print = (what: Partial<PrintView> = {}): PrintView => ({
  id: 1,
  name: 'Lid',
  version: '428728d9',
  at: '2026-12-22T10:00:00Z',
  result: 'ok',
  test_piece: null,
  pieces: null,
  note: null,
  target: 'default',
  printed_with: null,
  outdated: false,
  outdated_by: null,
  asks: false,
  other_target: false,
  fits: [],
  past: [],
  whole: false,
  confirmed: false,
  failure: null,
  answers: null,
  ...what,
});

const row = (feature: string, fit: FitRow['fit']): FitRow => ({ feature, fit }) as FitRow;

afterEach(() => setLocale('en'));

describe('the parts by what they need (spec section 7, "Modes")', () => {
  it('lists every part once, in the order of the work', async () => {
    const { groups } = await open('workshop');
    expect(groups()).toEqual([
      ['report', ['spur_gear']],
      ['check', ['motor_mount', 'cover']],
    ]);
  });

  it('puts a part under reprint with the edit that did it, and undo takes it off (F-905)', async () => {
    const { state, part, groups } = await open('workshop');
    await state.edit('record_print', { part: 'motor_mount', result: 'ok' }, 'Mark motor_mount as printed');
    await expect.poll(() => needOf(part('motor_mount'))).toBe('report');
    expect(rowStatus(part('motor_mount'))).toBe('Dec 22, 2026');
    expect(rowNote(part('motor_mount'))).toBeNull();

    for (const value of ['5 mm', '6 mm']) {
      const done = await state.edit('set_parameter', { name: 'base_t', value }, `Set base_t to ${value}`);
      expect(done?.ok).toBe(true);
    }
    await expect.poll(() => needOf(part('motor_mount'))).toBe('reprint');
    expect(groups()[1]).toEqual(['reprint', ['motor_mount']]);
    // The first edit away from the printed version made it outdated, not the last one.
    await expect.poll(() => rowNote(part('motor_mount'))).toBe('Changed since the print: Set base_t to 5 mm');
    // The group says "Reprint", so the row names the new version's own status.
    expect(rowStatus(part('motor_mount'))).not.toContain('outdated');

    await state.undo();
    await state.undo();
    await expect.poll(() => needOf(part('motor_mount'))).toBe('report');
    expect(rowNote(part('motor_mount'))).toBeNull();
  });
});

describe('a part printed in another material (F-904)', () => {
  it('says to print it again, in the list and on the greyed button', async () => {
    const { core, state, actions, view, part } = await open('hinges');
    view.mode = 'print';
    await state.selectTarget({ part: { part: 'mount' } }, false);
    await expect.poll(() => state.partInView?.id).toBe('mount');
    expect(actions.get('prep.report').enabled?.()).toBe(true);
    const { revision } = (await core.invoke('project_snapshot')).slices.project!;
    await core.invoke('edit_call', { tool: 'set_target', input: { material: 'petg' }, label: 'PETG', confirmed: true, based_on: revision });
    await expect.poll(() => part('mount').prints.some((p) => p.other_target)).toBe(true);
    expect(needOf(part('mount'))).toBe('report');
    const again = 'Printed on another printer or in another material. Print it again to report the fit.';
    expect(rowNote(part('mount'))).toBe(again);
    const report = actions.get('prep.report');
    expect(report.enabled?.()).toBe(false);
    expect(t(report.why!()!)).toBe(again);
    // The row opens the prints, which say the same.
    view.showAssistant();
    actions.run('prep.part.mount');
    expect(view.showsFit).toBe(true);
  });
});

describe('the part on the plate', () => {
  it('is the one in view, else the last one, else the first of the list, and is never selected by itself (F-110)', async () => {
    const { state, view } = await open('hinges');
    expect(partOnPlate(state, view)?.id).toBe('mount');
    expect(state.partInView).toBeNull();
    view.lastPart = 'lid';
    expect(partOnPlate(state, view)?.id).toBe('lid');
    await state.selectTarget({ part: { part: 'mount' } }, false);
    await expect.poll(() => partOnPlate(state, view)?.id).toBe('mount');
    view.lastPart = 'gone';
    await state.run('selection_clear');
    await expect.poll(() => state.partInView).toBeNull();
    expect(partOnPlate(state, view)?.id).toBe('mount');
  });

  it('counts in Print prep alone', async () => {
    const { state, view } = await open('hinges');
    expect(partShown(state, view)).toBeNull();
    view.mode = 'print';
    expect(partShown(state, view)?.id).toBe('mount');
  });

  it('says why the plate is empty', () => {
    const body = { body: 'main', standard_part: false } as PartMesh['bodies'][number];
    const mesh = (what: Partial<PartMesh> = {}): PartMesh => ({ part: 'a', state: 'ready', error: null, bodies: [body], ...what });
    const lies = { part: 'a', plate: {}, pose: {} } as OnPlate;
    const off: OnPlate = { ...lies, pose: null };
    const checks = (lost: string | null) => ({ orientation: { lost } }) as PartChecks;
    const made = { name: 'pla', target: null } as MadeFor;
    expect(whyOffPlate(null, null, mesh(), undefined)).toBe('target');
    expect(whyOffPlate(null, made, mesh(), undefined)).toBe('unreadable');
    expect(whyOffPlate(lies, made, mesh(), checks(null))).toBeNull();
    expect(whyOffPlate(off, made, mesh(), checks('rib.end'))).toBe('lost');
    expect(whyOffPlate(off, made, mesh({ bodies: [{ ...body, standard_part: true }] }), checks(null))).toBe('empty');
    // The view names a rebuild that runs or stopped by itself.
    expect(whyOffPlate(off, made, mesh({ state: 'building' }), undefined)).toBeNull();
    expect(whyOffPlate(off, made, mesh({ state: 'failed' }), undefined)).toBeNull();
    expect(plateOf([lies], 'b')).toBeNull();
  });
});

describe('the print records (F-903, F-904)', () => {
  it('say how each print stands', () => {
    const stands = (what: Partial<PrintView>) => [standingOf(print(what)), standingText('lid', print(what))];
    expect(stands({ asks: true })).toEqual(['pending', 'Report pending']);
    expect(stands({ asks: true, fits: [row('seat', 'fits'), row('pin', 'too_tight'), row('slot', null)] })).toEqual(['off', 'Does not fit · Pin']);
    expect(stands({ confirmed: true })).toEqual(['confirmed', 'Fit confirmed']);
    expect(stands({ result: 'failed', outdated: true })).toEqual(['failed', 'Print failed']);
    expect(stands({ result: 'failed', failure: { cause: 'sagged', photo: null } })).toEqual(['failed', 'Print failed · Something sagged']);
    expect(stands({ outdated: true, outdated_by: '<b>Set wall</b>' })).toEqual(['outdated', 'Outdated · <b>Set wall</b>']);
    expect(stands({ outdated: true })).toEqual(['outdated', 'Outdated']);
    expect(stands({ other_target: true })[0]).toBe('other');
    expect(stands({})[0]).toBe('ok');
  });

  it('come newest first, each with its part', async () => {
    const { state } = await open('hinges');
    const records = printRecords(state.parts);
    expect(records.map((r) => r.part)).toEqual(['lid', 'mount']);
    expect(records[0]!.print.id).toBeGreaterThan(records[1]!.print.id);
  });

  it('name a good print that is not the newest, and a failed one of this version', async () => {
    const { part } = await open('hinges');
    const mount = part('mount');
    const ready = { ...mount, prints: [print({ result: 'failed' })], lifecycle: { ...mount.lifecycle, status: 'print_ready' as const } };
    expect(needOf(ready)).toBe('print');
    expect(rowNote(ready)).toBe('The last print failed');
    const lifted = print({ result: 'failed', failure: { cause: 'corner_lifted', photo: null } });
    expect(rowNote({ ...ready, prints: [lifted] })).toBe('The last print failed: A corner lifted');
    const unknown = { ...mount, prints: [print({ outdated: true })], lifecycle: { ...mount.lifecycle, outdated: true } };
    expect(rowNote(unknown)).toBe('Changed since the print');
  });
});

describe('the fit table on the printer card (F-501)', () => {
  it('is calibrated or default, with the step that is due', async () => {
    const { part, state } = await open('hinges');
    const made = part('mount').made_for!;
    const checks = state.checks.find((c) => c.part === 'mount');
    expect(fitTable(null, checks)).toBeNull();
    expect(fitTable({ ...made, target: null }, checks)).toBeNull();
    expect(fitTable(made, undefined)).toEqual({ text: 'prep.table.default', ok: false, step: 'coupon' });
    expect(fitTable({ ...made, target: { ...made.target!, calibrated: true } }, undefined)).toEqual({ text: 'prep.table.calibrated', ok: true, step: null });
    // A calibration without the steel pin, on a part whose holes need it.
    const calibrated = { ...made, target: { ...made.target!, calibrated: true } };
    const fits = { ...checks!.fits!, fit_source: 'estimated:bambu-lab-p1s/pla', open: ['hole_shrink' as const], ready: [] };
    expect(fitTable(calibrated, { ...checks!, fits })).toEqual({ text: 'prep.table.partly', ok: false, step: 'rest' });
    expect(fitTable(calibrated, { ...checks!, fits: { ...fits, ready: ['p1s'] } })?.step).toBe('apply');
  });
});

describe('the actions of Print prep (NF-20)', () => {
  it('greys what is to come or cannot run, and says why', async () => {
    const { actions, state, view } = await open('workshop');
    view.mode = 'print';
    const why = (id: string) => (actions.isEnabled(id) ? null : actions.get(id).why?.());
    expect(why('prep.split')).toBe('prep.splitLater');
    // The only part with its checks passed is printed already.
    expect(why('prep.plate')).toBe('plates.whyNothing');
    expect(why('prep.orient')).toBeNull();
    expect(why('prep.report')).toBeNull();
    await state.selectTarget({ part: { part: 'motor_mount' } }, false);
    await expect.poll(() => why('prep.report')).toBe('prep.whyNoReport');
    view.mode = 'design';
    await state.run('selection_clear');
    await expect.poll(() => why('prep.orient')).toBe('prep.whyPickPart');
    expect(why('prep.report')).toBe('prep.whyPickPart');
  });

  it('records a print of the part whose button was pressed, from the form alone (F-903, AC-23)', async () => {
    const { core, actions, state, view, part } = await open('workshop');
    view.mode = 'print';
    actions.run('print.record.motor_mount');
    await expect.poll(() => view.recording?.part).toBe('motor_mount');
    expect(state.partInView?.id).toBe('motor_mount');
    expect(view.showsFit).toBe(true);
    expect(core.calls.some((c) => c.command === 'edit_call')).toBe(false);
    view.recording!.note = '  clean  ';
    actions.run('print.record.submit');
    await expect.poll(() => view.recording).toBeNull();
    await expect.poll(() => part('motor_mount').prints.map((p) => [p.result, p.note])).toEqual([['ok', 'clean']]);
  });

  it('a row of the list shows its part, and the fit report of one that waits for it', async () => {
    const { actions, state, view } = await open('workshop');
    actions.run('prep.part.motor_mount');
    expect(view.mode).toBe('print');
    expect(view.showsFit).toBe(false);
    await expect.poll(() => state.partInView?.id).toBe('motor_mount');
    actions.run('prep.part.spur_gear');
    expect(view.showsFit).toBe(true);
    await expect.poll(() => state.partInView?.id).toBe('spur_gear');
    expect(actions.get('prep.part.spur_gear').pressed?.()).toBe(true);
  });

  it('every action has its text in both languages (NF-19)', async () => {
    const { actions } = await open('workshop');
    for (const language of ['en', 'de'] as const) {
      setLocale(language);
      for (const action of actions.all()) {
        expect(t(action.label(), action.params?.())).not.toBe(action.label());
      }
    }
  });
});
