// The checks slice of the mocked core (F-504), as the core's checks.rs
// gives it. Each part is checked against what the parts slice says it is
// made for. A box stands on the plate with nothing hanging over, so its
// overhang check passes; a test can make a part's checks find something
// else.
import type { CheckResult, PartChecks, PartMesh, PartView, PrintCheckStatus } from './types';

/** The overhang limit from the rules engine's data (crates/acw-rules/data/printability.toml). */
export const OVERHANG_MAX_DEG = 45;

const ORDER: PrintCheckStatus[] = ['pass', 'warn', 'fail'];

/** The worst of the results' statuses, as the core works it out. */
export function worstOf(results: CheckResult[]): PrintCheckStatus | null {
  return results.reduce<PrintCheckStatus | null>(
    (worst, r) => (worst === null || ORDER.indexOf(r.status) > ORDER.indexOf(worst) ? r.status : worst),
    null,
  );
}

/**
 * Each part's checks, from its meshes and what `parts` says it is made
 * for. `found` holds what a test made a part's checks find, by part.
 */
export function mockChecks(meshes: PartMesh[], parts: PartView[], found: Map<string, CheckResult[]>): PartChecks[] {
  return meshes.map((mesh) => {
    const made_for = parts.find((p) => p.id === mesh.part)?.made_for ?? null;
    if (!made_for) {
      return {
        part: mesh.part,
        state: 'unchecked',
        made_for,
        results: [],
        worst: null,
        error: { code: 'no_target', detail: `${mesh.part} is made for no printer yet` },
      };
    }
    if (mesh.state === 'failed') {
      return {
        part: mesh.part,
        state: 'unchecked',
        made_for,
        results: [],
        worst: null,
        error: { code: 'not_built', detail: mesh.error ?? '' },
      };
    }
    // Standard parts are references, no body of the part (F-401): checks leave them out.
    if (!mesh.bodies.some((b) => !b.standard_part)) {
      return {
        part: mesh.part,
        state: 'checked',
        made_for,
        results: [],
        worst: null,
        error: { code: 'check_failed', detail: 'the part has no body to check' },
      };
    }
    const flat: CheckResult[] = [{ check: 'overhang', status: 'pass', angle_deg: 0, limit_deg: OVERHANG_MAX_DEG, faces: [] }];
    const results = structuredClone(found.get(mesh.part) ?? flat);
    return { part: mesh.part, state: 'checked', made_for, results, worst: worstOf(results), error: null };
  });
}
