// A print that went wrong in the mocked core (F-907), after
// crates/acw-tools/src/print_failure.rs: what the user said of it in its
// record, and the changes that answer it. The mock knows turning the part,
// its foot, a roof for a hole on its side and another material;
// crates/acw-app/tests/print_failures.rs has every change on the real kernel.
import { mockFindingFixes, type MockFix } from './mock-fixes';
import { mockFoot } from './mock-optimize';
import type { Laid } from './mock-orientation';
import type {
  FailedPrintView,
  FailureCause,
  Fix,
  MadeFor,
  OutsideCause,
  ParameterView,
  PartChecks,
  PartView,
  PhotoView,
  PrintRemedy,
  PrintView,
  Source,
  TakenPhoto,
  WentWrong,
} from './types';

interface Model {
  parts: PartView[];
  parameters: ParameterView[];
  made_for: MadeFor | null;
  laid?: Record<string, Laid>;
}

/** A photo as the picker answers it, already in the project's folder. */
export const MOCK_PHOTO: TakenPhoto = {
  file: '5d41402abc4b2a76b9719d911017c5925d41402abc4b2a76b9719d911017c592.jpg',
  size_px: [1200, 900],
};

const CAUSES: readonly unknown[] = ['came_off', 'corner_lifted', 'sagged', 'strings', 'broke_along_layer', 'broke_elsewhere', 'does_not_fit'] satisfies WentWrong[];

const source = (title: string, page: string): Source => ({ title, url: `https://example.com/${page}`, checked: '2026-12-29' });
const FALLS_OFF = source('Warping, falling off, collapsing (Bambu Lab Wiki)', 'falling-off');
const CORNERS = source('How to design parts for FDM (Protolabs Network)', 'corners');
const OVERHANG = source('Overhang (Bambu Lab Wiki)', 'overhang');
const STRINGS = source('Stringing and oozing (Bambu Lab Wiki)', 'stringing');
const STRENGTH = source('Strong FDM prints (MakerVerse)', 'strength');

type Outside = [OutsideCause, FailedPrintView['outside'][number]['at']];

/** The causes outside the design and where they were published, a few of those in crates/acw-rules/data/print_failures.toml. */
const OUTSIDE: Record<FailureCause, { of: Outside[]; by: Source }> = {
  came_off: { of: [['dirty_plate', 'printer'], ['first_layer', 'printer'], ['wrong_plate', 'slicer'], ['cold_bed', 'slicer'], ['no_brim', 'slicer']], by: FALLS_OFF },
  corner_lifted: { of: [['no_brim', 'slicer'], ['dirty_plate', 'printer'], ['cold_bed', 'slicer'], ['draught', 'printer'], ['strong_fan', 'slicer']], by: FALLS_OFF },
  sagged: { of: [['no_supports', 'slicer'], ['weak_fan', 'slicer'], ['too_fast', 'slicer'], ['too_hot', 'slicer']], by: OVERHANG },
  strings: { of: [['wet_filament', 'filament'], ['retraction', 'slicer'], ['too_hot', 'slicer'], ['worn_nozzle', 'printer']], by: STRINGS },
  broke_along_layer: { of: [['too_cold', 'slicer'], ['strong_fan', 'slicer'], ['clogged_nozzle', 'printer']], by: STRENGTH },
  broke_elsewhere: { of: [['few_walls', 'slicer']], by: STRENGTH },
};

/** The project's folder lacks the photos in `lacking`. */
function photoView(file: unknown, lacking: ReadonlySet<string>): PhotoView | null {
  return typeof file === 'string' ? { file, missing: lacking.has(file) } : null;
}

/** What a record keeps of `failure`, as record_print takes it; the reason in words when it cannot be. */
export function mockFailure(failure: unknown, result: unknown, lacking: ReadonlySet<string>): PrintView['failure'] | string {
  if (failure === undefined) return null;
  const { cause, photo } = failure as { cause?: unknown; photo?: unknown };
  if (result !== 'failed') return 'only a print that failed says what went wrong';
  if (!CAUSES.includes(cause) || cause === 'does_not_fit') return 'that is no way a print goes wrong';
  return { cause: cause as FailureCause, photo: photoView(photo, lacking) };
}

/** The failed print that a new one of `part` answers: the last print of the part, where that failed. */
export function mockAnswers(part: PartView): PrintView['answers'] {
  const last = part.prints.find((print) => print.test_piece === null);
  return last?.result === 'failed' ? { id: last.id, at: last.at, cause: last.failure?.cause ?? null } : null;
}

/** `parts` with what `report_failure` makes of a record, and what it answers; the reason when it cannot. */
export function mockReportFailure(
  args: Record<string, unknown>,
  parts: PartView[],
  lacking: ReadonlySet<string>,
): { parts: PartView[]; part: string; measure: Record<string, unknown> } | { why: string; field: string } {
  const { record, cause, photo, note } = args;
  const part = parts.find((p) => p.prints.some((print) => print.id === record));
  const print = part?.prints.find((one) => one.id === record);
  if (!part || !print) return { why: `there is no print ${String(record)}`, field: 'record' };
  if (print.test_piece) return { why: 'a test piece is no print of the part', field: 'record' };
  if (!CAUSES.includes(cause)) return { why: 'that is no way a print goes wrong', field: 'cause' };
  const fails = cause !== 'does_not_fit';
  const said: PrintView = {
    ...print,
    result: fails ? 'failed' : 'ok',
    failure: fails ? { cause: cause as FailureCause, photo: photoView(photo, lacking) } : null,
    note: typeof note === 'string' ? note.trim() || null : print.note,
  };
  const now = parts.map((p) => ({
    ...p,
    prints: p.prints.map((one) => {
      if (one.id === record) return said;
      const { answers } = one;
      if (answers?.id !== record) return one;
      return { ...one, answers: answers && said.failure ? { ...answers, cause: said.failure.cause } : null };
    }),
  }));
  return { parts: now, part: part.id, measure: { record, part: part.id, cause, result: said.result } };
}

/** The failed print as the card shows it. */
export function mockFailedPrint(part: string, print: PrintView, cause: FailureCause): FailedPrintView {
  const { of, by } = OUTSIDE[cause];
  return {
    part,
    record: print.id,
    at: print.at,
    cause,
    note: print.note,
    photo: print.failure?.photo ?? null,
    changed: print.outdated,
    may_be_the_design: cause !== 'strings',
    load: cause === 'broke_along_layer' || cause === 'broke_elsewhere' ? { axis: 'X', named: false } : null,
    outside: of.map(([what, at]) => ({ what, at, sources: [by] })),
    left: [],
  };
}

/** The changes that answer `cause` at `part` of `model`, whose checks are `checks`. `inPetg` is the model with the part in PETG. */
export function mockPrintFixes(cause: FailureCause, part: string, model: Model, checks: PartChecks | undefined, inPetg: Model | null): MockFix[] {
  const ways = checks?.orientation.ways ?? [];
  const now = ways.find((way) => way.chosen);
  const because = (made: MockFix | undefined, remedy: PrintRemedy, by: Source): MockFix[] => {
    if (!made) return [];
    const { result: _, ...fix } = made.fix;
    return [{ ...made, fix: { ...fix, remedy, sources: [by] } as Fix }];
  };
  const turned = (wanted: (way: (typeof ways)[number]) => boolean): MockFix | undefined => {
    const way = ways.find((one) => !one.chosen && one.fits && one.holds && one.face !== undefined && wanted(one));
    if (!way?.face) return undefined;
    const laid = { ...model.laid, [part]: { ...model.laid?.[part], face: way.face, up: undefined } };
    return { fix: { kind: 'turn', face: way.face }, model: { ...model, laid } };
  };
  const material = (): MockFix | undefined =>
    inPetg
      ? { fix: { kind: 'material', id: 'petg', was: 'PLA', name: 'PETG', was_heat_c: 57, heat_c: 68, was_z_mpa: 31, z_mpa: 35, care: ['dry'] }, model: inPetg }
      : undefined;
  switch (cause) {
    case 'came_off':
      return because(turned((way) => way.contact_mm2 > 1.25 * (now?.contact_mm2 ?? 0)), 'wider_foot', FALLS_OFF);
    case 'corner_lifted': {
      const { action, make } = mockFoot<Model>(part, now);
      return because({ fix: action, model: make(model) }, 'foot_chamfer', CORNERS);
    }
    case 'sagged': {
      const finding = checks?.results.find((result) => result.check === 'horizontal_hole' && result.status !== 'pass');
      const shape = finding ? mockFindingFixes(part, finding, model, [])[0] : undefined;
      const flat = turned((way) => way.support_mm3 < (now?.support_mm3 ?? 0));
      return [...because(shape, 'shape', OVERHANG), ...because(flat, 'no_overhang', OVERHANG)];
    }
    case 'strings':
      return [];
    case 'broke_along_layer':
      return [...because(turned((way) => way.strength_score > (now?.strength_score ?? 0)), 'along_layers', STRENGTH), ...because(material(), 'stronger', STRENGTH)];
    case 'broke_elsewhere':
      return because(material(), 'stronger', STRENGTH);
  }
}

/** What the core tells the model of the print with the user's question, in short. */
export function mockFacts(view: FailedPrintView, fixes: number): string {
  return `[From the app, not typed by the user] Print ${view.record} of part \`${view.part}\` went wrong: ${view.cause.replaceAll('_', ' ')}. The app tried ${fixes} changes that help.`;
}
