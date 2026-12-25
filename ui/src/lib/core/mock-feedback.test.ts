import { describe, expect, it } from 'vitest';
import { createMockCore } from './mock';
import type { CorrectionMeasure, EditResult, FitRow } from './types';

// The mocked core's fit feedback (F-904) gives the numbers of the rules
// engine (crates/acw-rules/src/feedback.rs), so the window's tests show
// what the app would.

async function opened() {
  const core = createMockCore();
  await core.invoke('project_open', { folder: '/projects/hinges' });
  const slices = async () => (await core.invoke('project_snapshot')).slices;
  const based_on = async () => (await slices()).project?.revision ?? 0;
  return {
    part: async (id: string) => (await slices()).parts.find((p) => p.id === id)!,
    fits: async () => (await slices()).fits,
    waiting: async (id: string) => (await slices()).checks.find((c) => c.part === id)!.waiting_corrections,
    asked: async (id: string) => ({ record: (await slices()).parts.find((p) => p.id === id)!.prints.find((p) => p.asks)!.id }),
    async edit(tool: string, input: unknown): Promise<EditResult> {
      return (await core.invoke('edit_call', { tool, input, label: tool, confirmed: true, based_on: await based_on() })).result;
    },
    async report(...fits: Pick<FitRow, 'feature' | 'fit'>[] | { feature: string; fit: string; measured_mm: number }[]): Promise<EditResult> {
      return (await core.invoke('edit_call', { tool: 'report_fit', input: { record: 1, fits }, label: 'Report', based_on: await based_on() })).result;
    },
    async proposal(part = 'mount'): Promise<EditResult & { measure: CorrectionMeasure }> {
      const input = { part };
      const answer = await core.invoke('edit_preview', { tool: 'propose_fit_correction', input, based_on: await based_on() });
      return answer as unknown as EditResult & { measure: CorrectionMeasure };
    },
    correctTable: async (part: string) => (await core.invoke('fit_table_correct', { part, label: 'Correct', based_on: await based_on() })).result,
    undo: async () => core.invoke('edit_undo', { based_on: await based_on() }),
  };
}

describe('fit feedback on the mocked core (F-904)', () => {
  it('moves a fit by one coupon step, or by what a measured hole lost if that is more', async () => {
    const core = await opened();
    await core.report({ feature: 'inserts', fit: 'too_tight' });
    const { measure } = await core.proposal();
    expect(measure.this_part).toEqual([expect.objectContaining({ was_mm: 4.404, now_mm: 4.504, value: 'hole_shrink', record: 1 })]);
    expect(measure.recommended).toBe('this_part');
    // The shrink is kept at the coupon's 6 mm, so a smaller hole gets a little more of it.
    expect(measure.fit_table?.values).toEqual([{ value: 'hole_shrink', was_mm: 0.186, now_mm: 0.236 }]);
    expect(measure.fit_table?.parts).toEqual(['mount', 'lid']);
    expect(measure.fit_table?.sizes[0]).toEqual({ part: 'mount', feature: 'inserts', size: 'diameter_mm', was_mm: 4.404, now_mm: 4.513 });

    await core.report({ feature: 'inserts', fit: 'too_tight', measured_mm: 3.8 });
    const lost = (4.404 - 3.8) / 2;
    expect((await core.proposal()).measure.this_part[0]?.now_per_side_mm).toBeCloseTo(lost, 3);
  });

  it('refuses what a print cannot show, and a size that is a slip', async () => {
    const core = await opened();
    expect((await core.report({ feature: 'gone', fit: 'fits' })).error).toMatchObject({ code: 'INVALID_INPUT', field: 'fits[0].feature' });
    expect((await core.report({ feature: 'seat', fit: 'too_tight', measured_mm: 2.2 })).error).toMatchObject({ field: 'fits[0].measured_mm' });
    expect((await core.report()).error).toMatchObject({ field: 'fits' });
    expect((await core.proposal()).error).toMatchObject({ code: 'INVALID_INPUT', field: 'part' });
  });

  it('asks about the print of the version now, and only on its own printer and material', async () => {
    const core = await opened();
    const asked = async () => (await core.part('mount')).prints.filter((p) => p.asks).map((p) => p.id);
    const vent = (diameter_mm: number) => core.edit('set_feature', { part: 'mount', id: 'vent', set: { diameter_mm } });
    expect(await asked()).toEqual([1]);
    expect((await vent(6)).ok).toBe(true);
    await core.edit('record_print', { part: 'mount', result: 'ok' });
    expect(await asked()).toEqual([3]);
    // Back to the version of the first print: it shows the vent as drawn.
    await vent(5);
    expect(await asked()).toEqual([1]);
    expect((await core.edit('set_target', { material: 'petg' })).ok).toBe(true);
    expect(await asked()).toEqual([]);
    expect((await core.report({ feature: 'vent', fit: 'fits' })).error).toMatchObject({ field: 'record' });
  });

  it('says why a plain hole stays out of the table', async () => {
    const core = await opened();
    await core.report({ feature: 'vent', fit: 'too_tight' });
    const alone = (await core.proposal()).measure;
    expect(alone.fit_table).toBeUndefined();
    expect(alone.no_fit_table).toContain('vent: it is a plain hole');
    await core.report({ feature: 'seat', fit: 'too_tight' });
    expect((await core.proposal()).measure.fit_table?.leaves).toEqual([
      { feature: 'vent', why: 'it is a plain hole, whose diameter comes from the design' },
    ]);
  });

  it('keeps a correction to the size it was made at', async () => {
    const core = await opened();
    const vent = (diameter_mm: number) => core.edit('set_feature', { part: 'mount', id: 'vent', set: { diameter_mm } });
    const drawn = async () => (await core.part('mount')).prints[0]?.fits.find((f) => f.feature === 'vent')?.drawn_mm;
    const print = () => core.edit('record_print', { part: 'mount', result: 'ok' });
    await core.report({ feature: 'vent', fit: 'too_tight' });
    await core.edit('propose_fit_correction', { part: 'mount' });
    await print();
    expect(await drawn()).toBe(5.1);
    expect(await core.waiting('mount')).toEqual([]);

    const moved = await vent(8);
    expect(moved.warnings.map((w) => [w.code, w.feature, w.message])).toEqual([
      [
        'CORRECTION_WAITS',
        'vent',
        'the correction of vent is from a print of 5 mm and does not hold at 8 mm, so it is drawn as designed again; print it to see how it fits (F-904)',
      ],
    ]);
    expect(await core.waiting('mount')).toEqual([{ feature: 'vent', made_at_mm: 5, now_mm: 8, from_table: false }]);
    await print();
    expect(await drawn()).toBe(8);
    // What the user said of a print at the new size is all there is to know.
    const { record } = await core.asked('mount');
    await core.edit('report_fit', { record, fits: [{ feature: 'vent', fit: 'fits' }] });
    expect(await core.waiting('mount')).toEqual([]);

    await vent(5);
    expect(await core.waiting('mount')).toEqual([]);
    await print();
    expect(await drawn()).toBe(5.1);
    // The print at 8 mm speaks for that size again.
    expect((await vent(8)).warnings[0]?.message).toContain('showed that it fits there');
  });

  it('follows a parameter, a bearing and the kind of a hole', async () => {
    const core = await opened();
    const set = (id: string, change: Record<string, unknown>) => core.edit('set_feature', { part: 'mount', id, set: change });
    await core.report({ feature: 'vent', fit: 'too_tight' }, { feature: 'seat', fit: 'too_tight' }, { feature: 'inserts', fit: 'too_tight' });
    await core.edit('propose_fit_correction', { part: 'mount' });
    await core.edit('make_parameter', { name: 'vent_d', part: 'mount', id: 'vent', field: 'diameter_mm' });
    expect(await core.waiting('mount')).toEqual([]);
    expect((await core.edit('set_parameter', { name: 'vent_d', value: '8 mm' })).warnings).toHaveLength(1);
    await set('seat', { size: '623' });
    expect(await core.waiting('mount')).toEqual([
      { feature: 'seat', made_at_mm: 22, now_mm: 10, from_table: true },
      { feature: 'vent', made_at_mm: 5, now_mm: 8, from_table: false },
    ]);
    // Another kind is another fit, so nothing waits: the note is on the default table alone.
    expect((await set('inserts', { kind: 'clearance' })).warnings.map((w) => w.code)).toEqual(['FIT_UNCALIBRATED']);
    expect((await core.waiting('mount')).map((w) => w.feature)).toEqual(['seat', 'vent']);
  });

  it('moves no value of the table that another reported hole fits with', async () => {
    const core = await opened();
    await core.report({ feature: 'inserts', fit: 'too_tight' }, { feature: 'seat', fit: 'fits' });
    const { measure } = await core.proposal();
    expect(measure.this_part.map((c) => c.feature)).toEqual(['inserts']);
    expect(measure.no_fit_table).toContain('inserts: seat takes the same value from the table and fits');
  });

  it('keeps the corrected table in the library when the project is undone', async () => {
    const core = await opened();
    const table = async () => (await core.fits()).tables.find((t) => t.printer === 'bambu-lab-p1s' && t.material === 'pla');
    await core.report({ feature: 'inserts', fit: 'too_tight' }, { feature: 'seat', fit: 'too_tight' });
    expect((await core.correctTable('mount')).ok).toBe(true);
    expect(await table()).toMatchObject({ corrected: true, calibrated: false, hole_shrink_mm: 0.236 });
    expect((await core.part('lid')).prints[0]?.outdated).toBe(true);
    await core.undo();
    expect((await core.part('lid')).prints[0]?.outdated).toBe(false);
    expect(await table()).toMatchObject({ corrected: true });
    // The library's table would be lost, so only the part can be corrected now.
    expect((await core.proposal()).measure.no_fit_table).toContain('the library holds another fit table');
  });
});
