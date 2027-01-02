// The checks slice of the mocked core (F-504, F-802), as the core's
// checks.rs gives it. Each part is checked against what the parts slice
// says it is made for, as it lies on the plate. A box stands there with
// nothing hanging over, unless a test says so of a way to lie, with no hole
// on its side and no hollow, and its walls are as thick as the gearbox's 4 mm
// base, so all these checks pass; its fit in the printer's usable volume is worked out as
// `acw_print::Usable::fit` does it. The wall limits follow the
// target's nozzle, so another one can change a result (F-805). A test can
// give a part another wall, or make its checks find something else.
import { heldBySupports } from '../checks';
import { moduleOf } from './mock-gears';
import type { MockBox } from './mock-mesh';
import { resolve } from './mock-model';
import { mockLies, mockLying, type Laid, type WayChange } from './mock-orientation';
import type { AcceptedWarning, CheckName, CheckResult, NotChecked, ParameterView, PartChecks, PartMesh, PartView, PrinterProfile, PrintCheckStatus } from './types';

/** The overhang limit from the rules engine's data (crates/acw-rules/data/printability.toml). */
export const OVERHANG_MAX_DEG = 45;
/** The widest hole on its side and the longest bridge that print without support, from the same data. */
const HOLE_MAX_MM = 6.35;
const BRIDGE_MAX_MM = 10;
/** Two perimeters of the P1S's line at `nozzle` mm, such as 0.42 mm at 0.4: every material asks for two. */
const minWall = (nozzle: number) => Math.round(200 * (nozzle + 0.02)) / 100;
/** The mocked core measures no wall: each box reports the gearbox's 4 mm base. */
const WALL_MM = 4;

/** A wall check on a wall of `mm`, against `limit`; one past it names a side of the part. */
function wallResult(check: 'min_wall' | 'smallest_feature', mm: number, limit: number, mesh: PartMesh): CheckResult {
  const side = mesh.bodies.flatMap((b) => b.faces.flat()).find((name) => name.includes('.side['));
  const thin = mm < limit;
  const past = check === 'min_wall' ? 'warn' : 'fail';
  return { check, status: thin ? past : 'pass', value_mm: mm, limit_mm: limit, faces: thin && side ? [side] : [] };
}

/** The smallest capital height that prints, in nozzles, for letters whose thinnest stroke is 15 % of it. The real core reads each letter's own. */
const TEXT_NOZZLES = 1.5 / 0.15;

/** The check on small letters, for a part with a text: its lowest capitals against the smallest that print (ACW-99). */
function textResult(part: PartView | undefined, nozzle: number): CheckResult[] {
  const texts = (part?.features ?? []).filter((f) => f.kind === 'text' && !f.suppressed);
  const heights = texts.flatMap(({ id, inputs }) => (typeof inputs.height_mm === 'number' ? [{ id, style: inputs.style, mm: inputs.height_mm }] : []));
  if (heights.length === 0) return [];
  const limit = TEXT_NOZZLES * nozzle;
  const small = heights.filter(({ mm }) => mm < limit);
  const faces = small.flatMap(({ id, style }) => (style === 'raised' ? [`${id}.outer`, `${id}.top`] : [`${id}.floor`, `${id}.wall`])).sort();
  const value_mm = Math.min(...heights.map(({ mm }) => mm));
  return [{ check: 'text_size', status: small.length > 0 ? 'warn' : 'pass', value_mm, limit_mm: limit, count: small.length, faces }];
}

/** The smallest module whose teeth print well, in nozzles, from crates/acw-rules/data/printability.toml. */
const TOOTH_NOZZLES = 2.5;

/** The check on fine teeth, for a part with a printed gear (F-410). */
function toothResult(part: PartView | undefined, nozzle: number, parameters: ParameterView[]): CheckResult[] {
  const gears = (part?.features ?? []).filter((f) => f.kind === 'gear' && !f.suppressed && f.inputs.bought !== true);
  const modules = gears.map((gear) => ({ id: gear.id, mm: moduleOf(gear, (value) => resolve(value, parameters)) }));
  if (modules.length === 0) return [];
  const limit = TOOTH_NOZZLES * nozzle;
  const fine = modules.filter(({ mm }) => mm < limit);
  return [
    {
      check: 'tooth_size',
      status: fine.length > 0 ? 'warn' : 'pass',
      value_mm: Math.min(...modules.map(({ mm }) => mm)),
      limit_mm: limit,
      count: fine.length,
      faces: fine.map(({ id }) => `${id}.teeth`).sort(),
    },
  ];
}

/** What a test made a part's checks find. */
export interface Found {
  results: CheckResult[];
  not_checked: NotChecked[];
}

const ORDER: PrintCheckStatus[] = ['pass', 'note', 'warn', 'fail'];

/** The worst of the results' statuses, as the core works it out: a finding the user answered for is no worse than a note. */
export function worstOf(results: CheckResult[], accepted: AcceptedWarning[] = []): PrintCheckStatus | null {
  const statuses = results.map((r) => (accepted.some((a) => a.check === r.check) ? 'note' : r.status));
  return statuses.reduce<PrintCheckStatus | null>(
    (worst, status) => (worst === null || ORDER.indexOf(status) > ORDER.indexOf(worst) ? status : worst),
    null,
  );
}

/** A warning the user accepted, as the part's graph keeps it (F-900): on which target, and what the check had found. */
export interface MockAccepted {
  target: string;
  reason: string | null;
  found: CheckResult;
}

/** A finding about holes on their side, without those that got a roof since (F-505): with none left, the check passes. */
function roofed(result: CheckResult, part: PartView | undefined): CheckResult {
  if (result.check !== 'horizontal_hole' || result.status === 'pass') return result;
  const holes = new Set((part?.features ?? []).filter((f) => f.inputs.roof).map((f) => f.id));
  const faces = (result.faces ?? []).filter((face) => !holes.has(face.split(/[.[]/)[0]!));
  return faces.length > 0 ? { ...result, faces } : { check: result.check, status: 'pass', limit_mm: result.limit_mm, faces };
}

/**
 * Whether the user's word on `seen` holds for `now`: the same check and
 * limits, no face they did not see, and no worse, as
 * `acw_checks::acceptance::covers` decides it. Like the core, a hundredth of
 * a millimetre and a tenth of a degree are no change. The core keeps a zone
 * accepted for that very part; the mocked parts are boxes, so theirs is the
 * same while its size is.
 */
export function mockCovers(seen: CheckResult, now: CheckResult): boolean {
  const past = (was = 0, is = 0) => (now.check === 'min_wall' ? was - is : is - was);
  return (
    now.status === 'warn' &&
    now.check === seen.check &&
    now.limit_mm === seen.limit_mm &&
    now.limit_deg === seen.limit_deg &&
    JSON.stringify(now.usable_mm) === JSON.stringify(seen.usable_mm) &&
    (now.unnamed_count ?? 0) <= (seen.unnamed_count ?? 0) &&
    (now.faces ?? []).every((face) => seen.faces?.includes(face)) &&
    (now.zones ?? []).every((zone) => seen.zones?.includes(zone)) &&
    past(seen.value_mm, now.value_mm) <= 0.01 &&
    (now.angle_deg ?? 0) <= (seen.angle_deg ?? 0) + 0.1 &&
    (now.count ?? 0) <= (seen.count ?? 0) &&
    JSON.stringify(now.size_mm) === JSON.stringify(seen.size_mm)
  );
}

/** Which of a part's `results` on `target` the user answered for, in their order: what they accepted, and what supports hold on a part printed `withSupports`. */
function acceptedOf(results: CheckResult[], target: string, entries: MockAccepted[], withSupports: boolean): AcceptedWarning[] {
  return results.flatMap((now) => {
    const entry = entries.find((e) => e.target === target && mockCovers(e.found, now));
    const supports = heldBySupports(now.check);
    if (!entry && !(withSupports && supports && (now.status === 'warn' || now.status === 'fail'))) return [];
    return [{ check: now.check, reason: entry?.reason ?? null, supports, whole_part: !entry }];
  });
}

type Usable = PrinterProfile['usable'];

/** Lengths closer than this, in mm, are equal (crates/acw-print/src/volume.rs). */
const SLACK_MM = 1e-6;

/** How far `size` reaches past `limit`: 0 within the slack, infinite for a length that is no number or below zero. */
function excessOf(size: number, limit: number): number {
  if (!Number.isFinite(size) || size < 0) return Infinity;
  return size <= limit + SLACK_MM ? 0 : size - limit;
}

/** The zones that leave a box of `w` by `d` no place on the plate inside the margin, each name once; none when it has one. */
function zonesInTheWay(usable: Usable, w: number, d: number): string[] {
  const margin = usable.edge_margin_mm;
  const zones = usable.exclusion_zones;
  const xMax = Math.max(usable.x_mm - margin - w, margin);
  const yMax = Math.max(usable.y_mm - margin - d, margin);
  const takes = (z: Usable['exclusion_zones'][number], x: number, y: number) =>
    x > z.x_min_mm - w + SLACK_MM && x < z.x_max_mm - SLACK_MM && y > z.y_min_mm - d + SLACK_MM && y < z.y_max_mm - SLACK_MM;
  const xs = [margin, ...zones.map((z) => Math.max(z.x_max_mm, margin))].filter((x) => x <= xMax + SLACK_MM);
  const ys = [margin, ...zones.map((z) => Math.max(z.y_max_mm, margin))].filter((y) => y <= yMax + SLACK_MM);
  if (xs.some((x) => ys.some((y) => !zones.some((z) => takes(z, x, y))))) return [];
  const names = zones
    .filter((z) => z.x_min_mm - w + SLACK_MM < xMax && z.x_max_mm - SLACK_MM > margin && z.y_min_mm - d + SLACK_MM < yMax && z.y_max_mm - SLACK_MM > margin)
    .map((z) => z.name);
  return [...new Set(names)];
}

/** 0 fits, 1 only past exclusion zones, 2 too big: the core's verdicts, best first. */
type Verdict = 0 | 1 | 2;

function place(usable: Usable, size: number[], limit: number[]): { excess: number[]; verdict: Verdict; zones: string[] } {
  const excess = limit.map((l, i) => excessOf(size[i] ?? NaN, l));
  if (excess.some((e) => e > 0)) return { excess, verdict: 2, zones: [] };
  const zones = zonesInTheWay(usable, size[0] ?? 0, size[1] ?? 0);
  return { excess, verdict: zones.length > 0 ? 1 : 0, zones };
}

/** The build_volume result of a box of `size` on a printer's usable volume: as modeled, or turned a quarter turn about Z. The core also tries a long part on the slant. */
export function mockVolume(usable: Usable, size: number[]): CheckResult {
  const limit = [usable.x_mm - 2 * usable.edge_margin_mm, usable.y_mm - 2 * usable.edge_margin_mm, usable.height_mm];
  const modeled = place(usable, size, limit);
  const turnedAround = place(usable, [size[1] ?? 0, size[0] ?? 0, size[2] ?? 0], limit);
  const quarter = turnedAround.verdict < modeled.verdict;
  const best = quarter ? turnedAround : modeled;
  const status: PrintCheckStatus = (['pass', 'warn', 'fail'] as const)[best.verdict];
  return {
    check: 'build_volume',
    status,
    ...(status === 'fail' ? { excess_mm: modeled.excess } : {}),
    size_mm: size,
    usable_mm: limit,
    ...(status === 'warn' ? { zones: best.zones } : {}),
    ...(quarter ? { turn_deg: 90 } : {}),
  };
}

/**
 * Each part's checks, from its meshes, its box and what `parts` says it is
 * made for. `usableOf` gives a printer's usable volume by id. `found`
 * holds what a test made a part's checks find, by part, `walls` the walls
 * it gave a part, in mm, and `stopped` the parts whose rebuild the worker
 * stopped. A part's flag on default fits is no check: `mockFitFlag` gives
 * it (F-501), `mockWaiting` the corrections that do not hold (F-904), and
 * `mockComponentNotes` what to know about its components (F-414). `laid`
 * says how a part was laid down, and `ways` what a test
 * made of the ways it could lie (F-506). `accepted` holds the warnings the
 * user accepted, by part, and `supported` the parts they print with supports
 * (F-900).
 */
export function mockChecks(
  meshes: PartMesh[],
  parts: PartView[],
  boxes: Map<string, MockBox>,
  usableOf: (printer: string) => Usable | undefined,
  found: Map<string, Found>,
  stopped: ReadonlySet<string> = new Set(),
  walls: ReadonlyMap<string, number> = new Map(),
  laid: Record<string, Laid> = {},
  ways: ReadonlyMap<string, Record<string, WayChange>> = new Map(),
  accepted: Record<string, MockAccepted[]> = {},
  parameters: ParameterView[] = [],
  supported: ReadonlySet<string> = new Set(),
): Omit<PartChecks, 'fits' | 'waiting_corrections' | 'components'>[] {
  return meshes.map((mesh) => {
    // A mirror image prints as its original does.
    const original = parts.find((p) => p.id === mesh.part)?.follows;
    const with_supports = supported.has(mesh.part) || (original !== undefined && original !== null && supported.has(original));
    const { made_for = null, not_printed: bought = false } = parts.find((p) => p.id === mesh.part) ?? {};
    const orientation = mockLies(laid[mesh.part]);
    if (!made_for || bought) {
      return {
        part: mesh.part,
        state: 'unchecked',
        made_for,
        results: [],
        not_checked: [],
        accepted: [],
        with_supports,
        worst: null,
        error: bought ? { code: 'bought', detail: `${mesh.part} is bought, so nobody prints it` } : { code: 'no_target', detail: `${mesh.part} is made for no printer yet` },
        orientation,
      };
    }
    if (mesh.state === 'failed') {
      return {
        part: mesh.part,
        state: 'unchecked',
        made_for,
        results: [],
        not_checked: [],
        accepted: [],
        with_supports,
        worst: null,
        error: { code: stopped.has(mesh.part) ? 'rebuild_stopped' : 'not_built', detail: mesh.error ?? '' },
        orientation,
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
        accepted: [],
        with_supports,
        worst: null,
        error: { code: 'no_shape', detail: 'the part has no body to check' },
        orientation,
      };
    }
    const box = boxes.get(mesh.part);
    const usable = made_for.target ? usableOf(made_for.target.printer.id) : undefined;
    const fits = (size: number[]) => !usable || mockVolume(usable, size).status !== 'fail';
    const lying = box && mockLying(box, laid[mesh.part] ?? {}, fits, ways.get(mesh.part));
    if (lying?.view.lost) {
      const { face, lost } = lying.view;
      return {
        part: mesh.part,
        state: 'checked',
        made_for,
        results: [],
        not_checked: [],
        accepted: [],
        with_supports,
        worst: null,
        error: { code: 'orientation_lost', detail: `the part cannot lie on ${face}: ${lost}; lay it down again with set_orientation` },
        orientation: lying.view,
      };
    }
    const angle = lying?.overhang_deg ?? 0;
    const wall = walls.get(mesh.part) ?? WALL_MM;
    const nozzle = made_for.target?.nozzle_mm ?? 0.4;
    const flat: CheckResult[] = [
      { check: 'overhang', status: angle > OVERHANG_MAX_DEG ? 'warn' : 'pass', angle_deg: angle, limit_deg: OVERHANG_MAX_DEG, faces: lying?.hangs ?? [] },
      { check: 'horizontal_hole', status: 'pass', limit_mm: HOLE_MAX_MM, faces: [] },
      { check: 'bridge', status: 'pass', limit_mm: BRIDGE_MAX_MM, faces: [] },
      { check: 'island', status: 'pass', count: 0, faces: [] },
      { check: 'trapped_volume', status: 'pass', count: 0, faces: [] },
      wallResult('min_wall', wall, minWall(nozzle), mesh),
      wallResult('smallest_feature', wall, nozzle, mesh),
      ...textResult(parts.find((p) => p.id === mesh.part), nozzle),
      ...toothResult(parts.find((p) => p.id === mesh.part), nozzle, parameters),
    ];
    // The corners are looked at once the part's main load is named (F-506).
    if (laid[mesh.part]?.load) flat.push({ check: 'sharp_corner', status: 'pass', count: 0, faces: [] });
    if (lying && usable) {
      flat.push(mockVolume(usable, lying.size));
    }
    const { results: all, not_checked } = structuredClone(found.get(mesh.part) ?? { results: flat, not_checked: [] });
    const results = all.map((result) => roofed(result, parts.find((p) => p.id === mesh.part)));
    const covered = acceptedOf(results, made_for.name, accepted[mesh.part] ?? [], with_supports);
    return {
      part: mesh.part,
      state: 'checked',
      made_for,
      results,
      not_checked,
      accepted: covered,
      with_supports,
      worst: worstOf(results, covered),
      error: null,
      orientation: lying?.view ?? orientation,
    };
  });
}
