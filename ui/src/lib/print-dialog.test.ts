import { afterEach, describe, expect, it } from 'vitest';
import type { NotSlicedCode, PrintDialogView } from './core';
import { CoreState } from './core-state.svelte';
import { createMockCore } from './core/mock';
import { setLocale } from './i18n/index.svelte';
import { bareNote, PRINT_JOB, sameOf, slicerWarning, stillWarns, whyHeld, whyNoJob, whyNotPrint } from './print-dialog';

afterEach(() => setLocale('en'));

async function project(name: string) {
  const core = createMockCore();
  const state = new CoreState(core);
  await state.start();
  await state.run('project_open', { folder: `/projects/${name}` });
  return { core, state };
}

describe('the print dialog (F-807)', () => {
  it('opens for a part whose checks passed, and says why for another one', async () => {
    const { state } = await project('enclosure');
    expect(whyNotPrint(state, { part: 'lid' })).toBeNull();
    // A check that runs is waited for.
    const [row, ...others] = state.checks;
    state.checks = [{ ...row!, state: 'checking', results: [], worst: null }, ...others];
    expect(whyNotPrint(state, { part: row!.part })).toBeNull();
    for (const worst of ['warn', 'fail'] as const) {
      state.checks = [{ ...row!, worst }, ...others];
      expect(whyNotPrint(state, { part: row!.part })).toBe('printDialog.whyChecks');
    }
    state.checks = [{ ...row!, worst: 'note', accepted: [{ check: 'overhang', reason: null, supports: true, whole_part: false }] }, ...others];
    expect(whyNotPrint(state, { part: row!.part })).toBeNull();
    expect(stillWarns(state, { part: row!.part })).toEqual(['Overhangs']);
    expect(whyNotPrint((await project('no-target')).state, { part: 'bracket' })).toBe('plates.whyNoTarget');
    expect(whyNotPrint(state, { plate: 1 })).toBe('plates.whyRebuilds');
  });

  it('does not open for a printer of another maker', async () => {
    const { state } = await project('enclosure');
    const { printers } = state.printers;
    const profiles = printers.map((printer) => ({ ...printer, profile: printer.profile && { ...printer.profile, vendor: 'Prusa' } }));
    state.printers = { ...state.printers, printers: profiles };
    expect(whyNotPrint(state, { part: 'lid' })).toBe('printDialog.whyPrinter');
  });

  it('starts only the job it shows, and says nothing of another part', async () => {
    const { core, state } = await project('enclosure');
    await state.printDialog({ part: 'lid' });
    const job = state.print!.job!;
    expect(await state.printPicture(job.id)).not.toBeNull();
    expect(await state.printPicture('0'.repeat(16))).toBeNull();
    await state.startPrint({ part: 'cover' }, job.id, 'Send');
    expect(state.exported?.result.ok).toBe(false);
    await state.startPrint({ part: 'lid' }, job.id, 'Send');
    expect(state.exported?.part).toBe(PRINT_JOB);
    expect(state.exported?.result.measure).toMatchObject({ sent_to: 'Bambu Connect' });
    core.installConnect(false);
    await state.startPrint({ part: 'lid' }, job.id, 'Send');
    expect(state.exported?.result.warnings[0]?.code).toBe('PRINT_NOT_SENT');
    await state.printDialog(null);
    await state.startPrint({ part: 'lid' }, job.id, 'Send');
    expect(state.exported?.result.ok).toBe(false);
    expect(sameOf({ part: 'lid' }, { part: 'lid' })).toBe(true);
    expect(sameOf({ part: 'lid' }, { plate: 1 })).toBe(false);
  });

  it('says when the job has no supports where some are needed (F-510)', async () => {
    const { state } = await project('enclosure');
    await state.printDialog({ part: 'lid' });
    const view = state.print!;
    expect(view.job!.support_grams).toBe(0);
    expect(bareNote(state, view)).toBeNull();
    expect(bareNote(state, { ...view, supports: true })).toContain('The slicer put no supports under what hangs over.');
    expect(bareNote(state, { ...view, supports: true, job: { ...view.job!, support_grams: 1.4 } })).toBeNull();
    expect(bareNote(state, { ...view, supports: true, job: null })).toBeNull();
    // A plate that has gone meanwhile names no part.
    expect(bareNote(state, { ...view, of: { plate: 9 }, supports: true })).toBeNull();
  });

  it('words every reason and warning, in every language', () => {
    const codes: NotSlicedCode[] = ['too_big', 'no_file', 'unknown_slicer', 'no_presets', 'no_printer', 'no_filament', 'presets_unreadable', 'not_started', 'failed', 'too_slow', 'no_slicer', 'not_for_connect'];
    const held: NonNullable<PrintDialogView['held']>[] = ['gone', 'not_checked', 'in_the_way', 'other_printer'];
    for (const locale of ['en', 'de'] as const) {
      setLocale(locale);
      for (const code of codes) expect(whyNoJob({ code, slicer: 'Bambu Studio', detail: null })).toMatch(/\.$/);
      expect(new Set(held.map((why) => whyHeld({ part: 'lid' }, why))).size).toBe(4);
      expect(slicerWarning('bed_temperature_too_high_than_filament')).not.toContain('bed_');
      // A new one of the slicer shows by its own name.
      expect(slicerWarning('some_new_thing')).toContain('some new thing');
    }
  });
});
