// The mocked core's part lifecycle (F-900): the rules of
// crates/acw-core/src/lifecycle.rs, on a stand-in for the part's version.
// The check results come from the mock's checks slice, which holds those of
// the model as it is. The prints are the part's own records (F-903), and the
// slicer 3MFs are kept by version, as their file names keep them.
import { mockHandle } from './mock-mesh';
import type { CheckName, InputValue, Lifecycle, MadeFor, ParameterView, PartChecks, PartMesh, PartView, PrintView } from './types';

/** What the mocked core knows of a project's slicer files, by part and version. */
export interface MockLifecycleFacts {
  /** The versions of each part that a slicer 3MF holds (F-509). */
  prepared: Map<string, Set<string>>;
}

export function noLifecycleFacts(): MockLifecycleFacts {
  return { prepared: new Map() };
}

/** What every part starts with until the mocked core derives its own. */
export const MOCK_MODELED: Lifecycle = { status: 'modeled', warnings: 0, failed: false, outdated: false };

/** The checks this version runs, as `acw_checks::CORE` and `WORKER` list them. */
export const REQUIRED_CHECKS: CheckName[] = ['overhang', 'min_wall', 'smallest_feature', 'build_volume'];

/**
 * A stand-in for a part's version (AD-14): its features as a rebuild reads
 * them, with each expression resolved. An edit to a parameter the part does
 * not use, an alias or an intent leaves it as it was, and so does a standard
 * part placed for reference, which is not made with the part (F-401).
 */
export function mockVersion(part: PartView, parameters: ParameterView[]): string {
  const resolve = (value: InputValue): InputValue => {
    if (Array.isArray(value)) return value.map(resolve);
    if (typeof value !== 'object' || value === null) return value;
    if ('expr' in value && typeof value.expr === 'string') {
      return parameters.find((p) => p.name === value.expr)?.value ?? null;
    }
    return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, resolve(v as InputValue)]));
  };
  const features = part.features
    .filter((f) => !f.suppressed && f.kind !== 'standard_part')
    .map((f) => [f.id, f.kind, resolve(f.inputs)]);
  return JSON.stringify([part.id, features]);
}

/** The part's version by its first 8 digits, as a print record and a file name carry it. */
export function mockPartVersion(part: PartView, parameters: ParameterView[]): string {
  return mockHandle(mockVersion(part, parameters)).slice(0, 8);
}

function add(by: Map<string, Set<string>>, part: string, version: string): void {
  by.set(part, new Set([...(by.get(part) ?? []), version]));
}

/** A print of `part` as it is now, recorded `at`, as `record_print` keeps it. */
export function mockPrint(part: PartView, made: MadeFor, parameters: ParameterView[], id: number, at: string): PrintView {
  return {
    id,
    version: mockPartVersion(part, parameters),
    at,
    result: 'ok',
    note: null,
    target: made.name,
    printed_with: structuredClone(made.target),
    outdated: false,
  };
}

/** The parts a mock project opens with: `printed` parts have a print of the version they open with. */
export function openingPrints(parts: PartView[], parameters: ParameterView[], printed: string[] = [], at = ''): PartView[] {
  let id = 0;
  return parts.map((part) => {
    if (!printed.includes(part.id) || !part.made_for) return part;
    id += 1;
    return { ...part, prints: [mockPrint(part, part.made_for, parameters, id, at)] };
  });
}

/** Note that a slicer 3MF now holds the part's version, as `export_slicer_3mf` writes it. */
export function prepare(facts: MockLifecycleFacts, part: PartView, parameters: ParameterView[]): void {
  add(facts.prepared, part.id, mockVersion(part, parameters));
}

/** The part's lifecycle, as the core derives it from its rebuild, its checks, its files and its prints. */
export function mockLifecycle(
  part: PartView,
  mesh: PartMesh | undefined,
  checks: PartChecks | undefined,
  parameters: ParameterView[],
  facts: MockLifecycleFacts,
): Lifecycle {
  const version = mockVersion(part, parameters);
  // F-903: only a print that came out counts, and only of this version.
  const short = mockPartVersion(part, parameters);
  const came = part.prints.filter((p) => p.result === 'ok');
  const printed = came.some((p) => p.version === short);
  const results = checks?.results ?? [];
  const warnings = results.filter((r) => r.status !== 'pass').length;
  // A check the target cannot measure does not hold the part.
  const required = REQUIRED_CHECKS.filter((c) => !checks?.not_checked.some((n) => n.check === c));
  const checked = warnings === 0 && required.every((c) => results.some((r) => r.check === c));
  const prepared = facts.prepared.get(part.id)?.has(version) ?? false;
  const failed = mesh?.state === 'failed';
  // Standard parts are references, no body of the part (F-401).
  const bodiless = mesh?.state === 'ready' && !mesh.bodies.some((b) => !b.standard_part);
  const status = printed
    ? 'printed'
    : failed || bodiless
      ? 'planned'
      : !checked
        ? 'modeled'
        : prepared
          ? 'print_ready'
          : 'checked';
  return { status, warnings, failed, outdated: !printed && came.length > 0 };
}
