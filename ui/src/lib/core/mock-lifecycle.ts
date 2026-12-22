// The mocked core's part lifecycle (F-900): the rules of
// crates/acw-core/src/lifecycle.rs, on a stand-in for the part's version.
// The check results come from the mock's checks slice, which holds those of
// the model as it is. The prints and the slicer 3MFs are kept by version, as
// the project's records and file names keep them.
import type { CheckName, InputValue, Lifecycle, ParameterView, PartChecks, PartMesh, PartView } from './types';

/** What the mocked core knows of a project's prints and slicer files, by part and version. */
export interface MockLifecycleFacts {
  /** The versions of each part that have a print recorded (F-903). */
  prints: Map<string, Set<string>>;
  /** The versions of each part that a slicer 3MF holds (F-509). */
  prepared: Map<string, Set<string>>;
}

export function noLifecycleFacts(): MockLifecycleFacts {
  return { prints: new Map(), prepared: new Map() };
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

function add(by: Map<string, Set<string>>, part: string, version: string): void {
  by.set(part, new Set([...(by.get(part) ?? []), version]));
}

/** The facts a mock project starts with: `printed` parts have a print of the version they open with. */
export function openingFacts(parts: PartView[], parameters: ParameterView[], printed: string[] = []): MockLifecycleFacts {
  const facts = noLifecycleFacts();
  for (const part of parts) {
    if (printed.includes(part.id)) add(facts.prints, part.id, mockVersion(part, parameters));
  }
  return facts;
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
  const prints = facts.prints.get(part.id) ?? new Set<string>();
  const printed = prints.has(version);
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
  return { status, warnings, failed, outdated: !printed && prints.size > 0 };
}
