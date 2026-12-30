// The mocked core's part lifecycle (F-900): the rules of
// crates/acw-core/src/lifecycle.rs, on a stand-in for the part's version.
// The check results come from the mock's checks slice, which holds those of
// the model as it is. The prints are the part's own records (F-903), and the
// slicer 3MFs are kept by version, as their file names keep them.
import { mockHandle } from './mock-mesh';
import { brokenInput, resolve as numberOf } from './mock-model';
import type {
  Blocker,
  CheckName,
  InputValue,
  Lifecycle,
  LifecycleStatus,
  MadeFor,
  NextStep,
  ParameterView,
  PartChecks,
  PartMesh,
  PartView,
  PrintCheckStatus,
  PrintView,
} from './types';

/** What each hole, seat and joint of a part is drawn at, by feature (mock-feedback.ts). */
export type Sizes = Record<string, number>;

/** What the mocked core knows of a project's slicer files, by part and version. */
export interface MockLifecycleFacts {
  /** The versions of each part that a slicer 3MF holds, each with how the part lies in it (F-509, F-506). */
  prepared: Map<string, Set<string>>;
  /** The build plates whose file is written, by `mockPlateKey` (F-511). */
  plates: Set<string>;
}

export function noLifecycleFacts(): MockLifecycleFacts {
  return { prepared: new Map(), plates: new Set() };
}

/** What every part starts with until the mocked core derives its own. */
export const MOCK_MODELED: Lifecycle = {
  status: 'modeled',
  failures: 0,
  warnings: 0,
  accepted: 0,
  failed: false,
  outdated: false,
  next: { step: 'checked', blockers: [] },
};

/** The checks a part must pass, as `acw_checks::CORE` and `WORKER` list them. A sharp corner is only a note, so nothing waits for it. */
export const REQUIRED_CHECKS: CheckName[] = [
  'overhang',
  'horizontal_hole',
  'bridge',
  'island',
  'trapped_volume',
  'min_wall',
  'smallest_feature',
  'build_volume',
];

/** Whether a check's status is a finding, which holds the part: a note is none. */
export function isFinding(status: PrintCheckStatus): status is 'warn' | 'fail' {
  return status === 'warn' || status === 'fail';
}

/**
 * A stand-in for a part's version (AD-14): its features as a rebuild reads
 * them, with each expression resolved. An edit to a parameter the part does
 * not use, an alias or an intent leaves it as it was, and so does a standard
 * part or a component placed for reference, which is not made with the
 * part (F-401, F-404).
 * `sizes` holds what each hole, seat and joint is drawn at: a corrected fit
 * table or feature makes another part (F-904).
 */
export function mockVersion(part: PartView, parameters: ParameterView[], sizes: Sizes = {}): string {
  const resolve = (value: InputValue): InputValue => {
    if (Array.isArray(value)) return value.map(resolve);
    if (typeof value !== 'object' || value === null) return value;
    if ('expr' in value && typeof value.expr === 'string') {
      // The number itself: one that a parameter holds now makes the same shape.
      return numberOf(value, parameters);
    }
    return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, resolve(v as InputValue)]));
  };
  const features = part.features
    .filter((f) => !f.suppressed && f.kind !== 'standard_part' && f.kind !== 'component')
    .map((f) => [f.id, f.kind, resolve(f.inputs)]);
  return JSON.stringify([part.id, features, sizes]);
}

/** The part's version by its first 8 digits, as a print record and a file name carry it. */
export function mockPartVersion(part: PartView, parameters: ParameterView[], sizes: Sizes = {}): string {
  return mockHandle(mockVersion(part, parameters, sizes)).slice(0, 8);
}

function add(by: Map<string, Set<string>>, part: string, version: string): void {
  by.set(part, new Set([...(by.get(part) ?? []), version]));
}

/** A print of `part` as it is now, recorded `at`, as `record_print` keeps it. */
export function mockPrint(part: PartView, made: MadeFor, parameters: ParameterView[], id: number, at: string, sizes: Sizes = {}): PrintView {
  return {
    id,
    name: part.name,
    version: mockPartVersion(part, parameters, sizes),
    at,
    result: 'ok',
    test_piece: null,
    pieces: null,
    note: null,
    target: made.name,
    printed_with: structuredClone(made.target),
    outdated: false,
    outdated_by: null,
    // The mocked core fills these for each patch (mock-feedback.ts).
    asks: false,
    other_target: false,
    fits: [],
    past: [],
    whole: false,
    confirmed: false,
    failure: null,
    answers: null,
  };
}

/** The parts a mock project opens with: `printed` parts have a print of the version they open with. */
export function openingPrints(
  parts: PartView[],
  parameters: ParameterView[],
  printed: string[] = [],
  at = '',
  sizesOf: (part: PartView) => Sizes = () => ({}),
): PartView[] {
  let id = 0;
  return parts.map((part) => {
    if (!printed.includes(part.id) || !part.made_for) return part;
    id += 1;
    return { ...part, prints: [mockPrint(part, part.made_for, parameters, id, at, sizesOf(part))] };
  });
}

/** Note that a slicer 3MF now holds the part's version as it `lies`, as `export_slicer_3mf` writes it. */
export function prepare(facts: MockLifecycleFacts, part: PartView, parameters: ParameterView[], sizes: Sizes, lies = ''): void {
  add(facts.prepared, part.id, mockVersion(part, parameters, sizes) + lies);
}

/** The part's lifecycle, as the core derives it from its rebuild, its checks, its files and its prints. */
export function mockLifecycle(
  part: PartView,
  mesh: PartMesh | undefined,
  checks: PartChecks | undefined,
  parameters: ParameterView[],
  facts: MockLifecycleFacts,
  sizes: Sizes = {},
  lies = '',
  /** The file of a build plate it lies on is written (F-511). */
  onPrepared = false,
): Lifecycle {
  const version = mockVersion(part, parameters, sizes);
  // F-903: only a print that came out counts, and only of this version.
  const short = mockPartVersion(part, parameters, sizes);
  // F-513: a test piece is no print of the part.
  const whole = part.prints.filter((p) => p.test_piece === null);
  const came = whole.filter((p) => p.result === 'ok');
  const printed = came.some((p) => p.version === short);
  // F-904: the user said of such a print that everything fits.
  const confirmed = came.some((p) => p.version === short && p.confirmed);
  const results = checks?.results ?? [];
  // F-900: a warning the user accepted holds nothing.
  const accepted = checks?.accepted ?? [];
  const holds = results.filter((r) => isFinding(r.status) && !accepted.some((a) => a.check === r.check));
  const failures = holds.filter((r) => r.status === 'fail').length;
  const warnings = holds.length - failures;
  // A check the target cannot measure does not hold the part.
  const required = REQUIRED_CHECKS.filter((c) => !checks?.not_checked.some((n) => n.check === c));
  const checked = holds.length === 0 && required.every((c) => results.some((r) => r.check === c));
  const prepared = onPrepared || (facts.prepared.get(part.id)?.has(version + lies) ?? false);
  // A worker that crashed says nothing about the part: its rebuild stopped.
  const failed = brokenInput(part, parameters) !== null;
  const stopped = mesh?.state === 'failed' && !failed;
  // Standard parts are references, no body of the part (F-401).
  const bodiless = mesh?.state === 'ready' && !mesh.bodies.some((b) => !b.standard_part);
  const status = confirmed
    ? 'fit_confirmed'
    : printed
      ? 'printed'
      : failed || bodiless
        ? 'planned'
        : !checked
          ? 'modeled'
          : prepared
            ? 'print_ready'
            : 'checked';
  const next = mockNextStep(status, {
    failed,
    building: mesh?.state === 'building',
    stopped,
    targeted: part.made_for?.target != null,
    checks: results,
    holds,
    required,
    prints: whole.filter((p) => p.version === short),
  });
  return { status, failures, warnings, accepted: accepted.length, failed, outdated: !printed && came.length > 0, next };
}

/** The step after `status`, and what blocks it, as `acw_core::lifecycle` derives them (F-906). */
function mockNextStep(
  status: LifecycleStatus,
  facts: {
    failed: boolean;
    building: boolean;
    stopped: boolean;
    targeted: boolean;
    checks: PartChecks['results'];
    /** Those that hold the part. */
    holds: PartChecks['results'];
    required: CheckName[];
    /** The part's prints of this version. */
    prints: PrintView[];
  },
): NextStep {
  const newest = (result: PrintView['result']): number | null =>
    facts.prints.filter((p) => p.result === result).reduce<number | null>((max, p) => Math.max(max ?? p.id, p.id), null);
  const blockers: Blocker[] = [];
  switch (status) {
    case 'planned':
      if (facts.failed) blockers.push({ kind: 'does_not_rebuild' });
      return { step: 'modeled', blockers };
    case 'modeled':
      if (facts.building) blockers.push({ kind: 'building' });
      if (facts.stopped) blockers.push({ kind: 'rebuild_stopped' });
      if (!facts.targeted) blockers.push({ kind: 'no_target' });
      for (const result of facts.holds) {
        if (isFinding(result.status)) blockers.push({ kind: 'finding', check: result.check, outcome: result.status });
      }
      if (!facts.building && !facts.stopped && facts.targeted) {
        for (const check of facts.required) {
          if (!facts.checks.some((r) => r.check === check)) blockers.push({ kind: 'unchecked', check });
        }
      }
      return { step: 'checked', blockers };
    case 'checked':
      return { step: 'print_ready', blockers };
    case 'print_ready': {
      const print = newest('failed');
      if (print !== null) blockers.push({ kind: 'print_failed', print });
      return { step: 'printed', blockers };
    }
    case 'printed': {
      // One on the part's own printer and material before any other: it can be reported on.
      const own = facts.prints.filter((p) => p.result === 'ok' && !p.other_target).map((p) => p.id);
      const print = own.length > 0 ? Math.max(...own) : newest('ok');
      if (print !== null) blockers.push({ kind: 'fit_unconfirmed', print });
      return { step: 'fit_confirmed', blockers };
    }
    case 'fit_confirmed':
      return { step: null, blockers };
  }
}
