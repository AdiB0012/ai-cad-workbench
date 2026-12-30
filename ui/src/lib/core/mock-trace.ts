// `trace_line` and `add_traced_body` in the mocked core (F-700, F-101), as
// crates/acw-tools/src/traced.rs and traced_body.rs answer them, cut down: a
// line goes straight from point to point, and the body along the lines is the
// box round them. The forms show what the calls answer, never what this file
// works out for itself.
import { mockBlueprints, NOTHING_BROUGHT, type Brought } from './mock-imports';
import { resolve } from './mock-model';
import type { OverRefusal } from './mock-over';
import type { InputValue, ParameterView, PartView, Sheet, TraceEdge, TraceView, Vec3 } from './types';

/** How far the mocked body lies from each line, in mm. */
const OFF_MM = 0.02;
/** A body is as high and as wide as this many of its walls. */
const WALLS = 3;

type Px = [number, number];
/** A traced line, and the bodies along lines, as the mock keeps them beside the features they are. */
export interface Traced {
  part: string;
  feature: string;
  edge: TraceEdge;
  file: string;
  curve_mm: Vec3[];
}
export interface Along {
  part: string;
  feature: string;
  lines: string[];
}

/** What a call adds to the part, or changes in it. */
interface Made {
  features: { id: string; kind: string; inputs: Record<string, InputValue> }[];
  brought: Brought;
  measure: Record<string, unknown>;
}

const placeOn = ({ corner_mm, right, down, mm_per_px }: Sheet, [x, y]: Px): Vec3 =>
  corner_mm.map((c, i) => Math.round((c + (right[i]! * x + down[i]! * y) * mm_per_px) * 1000) / 1000) as Vec3;

const pixelOn = ({ corner_mm, right, down, mm_per_px }: Sheet, at: Vec3): Px =>
  [right, down].map((way) => Math.round((way.reduce((sum, w, i) => sum + w * (at[i]! - corner_mm[i]!), 0) / mm_per_px) * 10) / 10) as Px;

/** `trace_line`: a new line of `part`, or one drawn anew. */
export function mockTrace(args: Record<string, unknown>, part: PartView, brought: Brought): Made | OverRefusal {
  const { id, blueprint: on, edge, points_px } = args as { id: string; blueprint: string; edge: TraceEdge; points_px: Px[] };
  const laid = mockBlueprints(brought).find((b) => b.id === on);
  if (!laid) return { message: `the project has no blueprint "${on}"`, field: 'blueprint' };
  const flat = laid.blueprint.plane === 'XY';
  const needs = edge === 'front' ? 'front' : edge === 'top' || edge === 'bottom' ? 'side' : 'top';
  if (flat !== (needs === 'top')) return { message: `this edge is traced on a ${needs} view`, field: 'edge', why: { kind: 'other_view', needs } };
  const along = laid.blueprint.plane === 'YZ' ? 1 : 0;
  const points = points_px.map((px) => placeOn(laid.sheet, px));
  if (edge !== 'front') {
    points.sort((a, b) => a[along] - b[along]);
    const turn = points.slice(1).findIndex((at, i) => at[along] - points[i]![along] < 0.005);
    if (turn >= 0) return { message: 'the line turns round', field: 'points_px', why: { kind: 'turns_round', first: turn + 1, second: turn + 2 } };
  }
  const [u, v] = flat ? [0, 1] : [along, 2];
  const own = points.map((at) => [at[u]!, at[v]!]);
  const drawn: Record<string, InputValue> = own.length === 2 ? { line: { from_mm: own[0]!, to_mm: own[1]! } } : { spline: { points_mm: own } };
  const { plane, offset_mm = 0 } = laid.blueprint;
  const inputs: Record<string, InputValue> = { on: { plane, ...(offset_mm !== 0 && { offset_mm }) }, entities: [{ id: 'edge', ...drawn }] };
  const others = (brought.lines ?? []).filter((line) => line.part !== part.id || line.feature !== id);
  const line: Traced = { part: part.id, feature: id, edge, file: laid.blueprint.file, curve_mm: points };
  const span = [0, 1].map((i) => [Math.min(...own.map((at) => at[i]!)), Math.max(...own.map((at) => at[i]!))]);
  return {
    features: [{ id, kind: 'sketch', inputs }],
    brought: { ...brought, lines: [...others, line], over: [...(brought.over ?? []), { part: part.id, sketches: [id], file: laid.blueprint.file }] },
    measure: { edge, point_count: points.length, span_mm: span },
  };
}

/** The lines of the project as the imports slice has them: each whose sketch is still there. */
export function mockTraces(brought: Brought, parts: PartView[]): TraceView[] {
  const has = (part: string, feature: string) => parts.some((p) => p.id === part && p.features.some((f) => f.id === feature && !f.suppressed));
  const laid = mockBlueprints(brought);
  return (brought.lines ?? [])
    .filter((line) => has(line.part, line.feature))
    .map(({ part, feature, edge, file, curve_mm }) => {
      const on = laid.find(({ blueprint }) => blueprint.file === file);
      const along = (brought.along ?? []).filter((body) => body.part === part && body.lines.includes(feature) && has(part, body.feature));
      // The front view gives the sections their outline; nothing runs along it.
      const bodies = edge === 'front' ? [] : along;
      return {
        part,
        feature,
        edge,
        blueprint: on?.id ?? null,
        points_px: on ? curve_mm.map((at) => pixelOn(on.sheet, at)) : [],
        curve_mm,
        bodies: bodies.map((body) => ({ feature: body.feature, off_mm: OFF_MM, at_mm: curve_mm[Math.floor(curve_mm.length / 2)]! })),
        followed: along.length > 0,
      };
    });
}

/** `add_traced_body`: its first and its last section, the loft through them and the shell. */
export function mockTracedBody(args: Record<string, unknown>, part: PartView, brought: Brought | undefined, parameters: ParameterView[]): Made | OverRefusal {
  const { id, lines: named, flat_at_mm, wall_mm, open, from_mm, to_mm, sections = [] } = args as {
    id: string;
    lines?: string[];
    flat_at_mm?: number;
    wall_mm?: InputValue;
    open?: string[];
    from_mm?: number;
    to_mm?: number;
    sections?: { id: string; at_mm: number }[];
  };
  const kept = brought ?? NOTHING_BROUGHT;
  const all = mockTraces(kept, [part]);
  const lines = all.filter((line) => (named ? named.includes(line.feature) : !line.followed));
  const of = (...edges: TraceEdge[]) => lines.filter(({ edge }) => edges.includes(edge));
  const missing = (edge: TraceEdge): OverRefusal => ({ message: `no line traces the ${edge} edge`, field: 'lines', why: { kind: 'no_line', edge } });
  if (of('top').length === 0) return missing('top');
  if (of('side', 'other_side').length === 0) return missing('side');
  if (of('bottom').length === 0 && flat_at_mm === undefined) return missing('bottom');
  if (of('top').length > 1) return { message: 'several lines trace the same edge', field: 'lines', why: { kind: 'several_lines', edge: 'top', lines: of('top').map((line) => line.feature).join(', ') } };
  const ends = lines.filter(({ edge }) => edge !== 'front').map(({ curve_mm }) => [curve_mm[0]![0], curve_mm.at(-1)![0]] as const);
  const [from, to] = [from_mm ?? Math.max(...ends.map(([first]) => first)), to_mm ?? Math.min(...ends.map(([, last]) => last))];
  if (to - from < 5) return { message: 'the lines do not run side by side', field: 'lines', why: { kind: 'no_shared_stretch' } };
  const wall = wall_mm === undefined ? null : resolve(wall_mm, parameters);
  const reach = (edges: TraceEdge[], i: 1 | 2) => of(...edges).flatMap((line) => line.curve_mm.map((at) => at[i]));
  const [low, high] = [flat_at_mm ?? Math.min(...reach(['bottom'], 2)), Math.max(...reach(['top'], 2))];
  const wide = 2 * Math.max(...reach(['side', 'other_side'], 1).map(Math.abs));
  const least = WALLS * (wall ?? 0);
  if (Math.min(high - low, wide) < least) {
    const why = { kind: 'lines_too_close', along: 'X', at: String(from), least: String(least) } as const;
    return { message: 'the lines are too near to each other', field: 'wall_mm', why };
  }
  const stations = [{ id: 'start', at_mm: from }, ...sections, { id: 'end', at_mm: to }].map((s) => ({ ...s, id: `${id}_${s.id}` }));
  const rect = { centre_mm: [0, (low + high) / 2], length_mm: wide, width_mm: high - low };
  const profiles = stations.map((s) => s.id);
  const sketches = stations.map((s) => ({ id: s.id, kind: 'sketch', inputs: { on: { plane: 'YZ', offset_mm: s.at_mm }, entities: [{ id: 'skin', rect }] } }));
  const faces = (open ?? [flat_at_mm === undefined ? 'end' : 'under']).map((opening) => ({ face: opening === 'under' ? `${id}.side[under]` : `${id}.${opening}` }));
  const shell = { id: `${id}_hollow`, kind: 'shell', inputs: { open: faces, thickness_mm: wall_mm!, direction: 'inward' } };
  const volume_mm3 = Math.round((to - from) * wide * (high - low) * 10) / 10;
  return {
    features: [...sketches, { id, kind: 'loft', inputs: { profiles, operation: 'new' } }, ...(wall === null ? [] : [shell])],
    brought: { ...kept, along: [...(kept.along ?? []).filter((body) => body.part !== part.id || body.feature !== id), { part: part.id, feature: id, lines: lines.map((line) => line.feature) }] },
    measure: {
      volume_mm3,
      volume_change_mm3: volume_mm3,
      body: 'main',
      along: 'X',
      from_mm: from,
      to_mm: to,
      left_out_mm: 0,
      sections: stations.map((s) => ({ sketch: s.id, at_mm: s.at_mm, width_mm: wide, height_mm: high - low })),
      lines: lines.filter(({ edge }) => edge !== 'front').map((line) => ({ line: line.feature, off_mm: OFF_MM, at_mm: (from + to) / 2 })),
    },
  };
}
