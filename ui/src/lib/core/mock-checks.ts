// The checks slice of the mocked core (F-504), as the core's checks.rs
// gives it. Each part is checked against what the parts slice says it is
// made for. A box stands on the plate with nothing hanging over, and its
// walls are as thick as the gearbox's 4 mm base, so its checks pass; a
// test can make a part's checks find something else.
import type { CheckResult, NotChecked, PartChecks, PartMesh, PartView, PrintCheckStatus } from './types';

/** The overhang limit from the rules engine's data (crates/acw-rules/data/printability.toml). */
export const OVERHANG_MAX_DEG = 45;
/** PLA's two perimeters of the P1S's 0.42 mm line at its 0.4 mm nozzle. */
export const MIN_WALL_MM = 0.84;
/** One nozzle diameter. */
export const SMALLEST_FEATURE_MM = 0.4;
/** The mocked core measures no wall: each box reports the gearbox's 4 mm base. */
const WALL_MM = 4;

/** What a test made a part's checks find. */
export interface Found {
  results: CheckResult[];
  not_checked: NotChecked[];
}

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
export function mockChecks(meshes: PartMesh[], parts: PartView[], found: Map<string, Found>): PartChecks[] {
  return meshes.map((mesh) => {
    const made_for = parts.find((p) => p.id === mesh.part)?.made_for ?? null;
    if (!made_for) {
      return {
        part: mesh.part,
        state: 'unchecked',
        made_for,
        results: [],
        not_checked: [],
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
        not_checked: [],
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
        not_checked: [],
        worst: null,
        error: { code: 'check_failed', detail: 'the part has no body to check' },
      };
    }
    const box: Found = {
      results: [
        { check: 'overhang', status: 'pass', angle_deg: 0, limit_deg: OVERHANG_MAX_DEG, faces: [] },
        { check: 'min_wall', status: 'pass', value_mm: WALL_MM, limit_mm: MIN_WALL_MM, faces: [] },
        { check: 'smallest_feature', status: 'pass', value_mm: WALL_MM, limit_mm: SMALLEST_FEATURE_MM, faces: [] },
      ],
      not_checked: [],
    };
    const { results, not_checked } = structuredClone(found.get(mesh.part) ?? box);
    return { part: mesh.part, state: 'checked', made_for, results, not_checked, worst: worstOf(results), error: null };
  });
}
