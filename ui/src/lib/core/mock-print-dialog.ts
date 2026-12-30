// The print slice for the mock core (F-807): the dialog of a part or a build
// plate, with the job a mocked slicer made for it. The rules mirror
// `crates/acw-app/src/print_dialog.rs`, so the UI can be tested without the
// core.
import { supportFor } from '../analyze';
import { mockHandle } from './mock-mesh';
import drawn from './mock-pictures.json';
import type { MockSlicing } from './mock-slicing';
import type { BuildPlateView, PartChecks, PartView, PrintDialogView, PrintOf, SlicerInUse, TargetView } from './types';

/** Stands for the picture of the sliced plate. */
export const MOCK_PLATE_PICTURE: string = drawn.isometric;

interface Printable {
  parts: PartView[];
  checks: PartChecks[];
  plates: BuildPlateView[];
}

/** The printers Bambu Connect sends to. */
const isForConnect = ({ printer }: TargetView): boolean => printer.name.startsWith('Bambu Lab');

/** Whether the checks of `part` passed; `null` while they run. */
function passed(part: string, checks: PartChecks[]): 'gone' | 'not_checked' | 'passed' | null {
  const row = checks.find((c) => c.part === part);
  if (!row) return 'gone';
  if (row.state === 'checking') return null;
  return row.state === 'checked' && row.error === null && row.worst !== 'warn' && row.worst !== 'fail' ? 'passed' : 'not_checked';
}

/** The dialog for `of`, whose model is as `version` says. */
export function mockPrintDialog(of: PrintOf, { parts, checks, plates }: Printable, slicing: MockSlicing, slicers: SlicerInUse, version: string): PrintDialogView {
  const view: PrintDialogView = { of, held: null, supports: false, job: null, not_sliced: null };
  const plate = 'plate' in of ? plates.find((p) => p.number === of.plate) : undefined;
  const names = 'part' in of ? [of.part] : (plate?.pieces.map((piece) => piece.part) ?? []);
  if (names.length === 0) return { ...view, held: 'gone' };
  const said = names.map((part) => passed(part, checks));
  const held = said.find((one) => one === 'gone' || one === 'not_checked');
  if (held === 'gone' || held === 'not_checked') return { ...view, held };
  if (said.includes(null)) return view;
  if (plate && plate.printable !== true) return { ...view, held: 'in_the_way' };
  const target = plate?.target ?? parts.find((p) => p.id === names[0])?.made_for?.target;
  if (!target) return { ...view, held: 'not_checked' };
  if (!isForConnect(target)) return { ...view, held: 'other_printer' };
  const supports = names.some((part) => (supportFor(checks.find((c) => c.part === part)!) ?? []).length > 0);
  const mass = names.reduce((sum, part) => sum + (parts.find((p) => p.id === part)?.weight?.mass_g ?? 0), 0);
  const job = slicing.job(target, mass, supports, slicers);
  if (job === null) return { ...view, supports };
  if ('code' in job) return { ...view, supports, not_sliced: job };
  const id = mockHandle(JSON.stringify([of, version, job.time_s])).slice(0, 16);
  // As Bambu Studio warns of PLA on the P1S, whose plate gets warmer than PLA stands.
  const warnings = target.material.id === 'pla' ? ['bed_temperature_too_high_than_filament'] : [];
  return { ...view, supports, job: { ...job, id, warnings, brim: false } };
}
