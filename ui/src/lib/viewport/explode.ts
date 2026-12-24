// How an assembly comes apart (F-109): for each part the way it comes
// off and how far, so that at the end each one stands free. Only the view
// moves, never the model (AD-01, AD-04): no number from here reaches the core.
//
// The order and the directions follow Li, Agrawala, Curless and Salesin,
// "Automated Generation of Interactive 3D Exploded View Diagrams" (SIGGRAPH
// 2008): take away, one after another, the unit that comes off with the
// shortest way, along one of the project's six directions in which no other
// unit that is still there stands in front of it. What stands in front is
// read off a grid of straight lines through the drawn meshes, as fine as a
// view needs. The same meshes at the same places always give the same answer.
import type { Pose } from '../core';
import type { ParsedMesh } from './mesh';

export type Vec3 = [number, number, number];

/** What moves as one: a part's printed bodies at one place, or the bought parts of one feature. */
export interface Unit {
  key: string;
  bodies: { mesh: ParsedMesh; pose: Pose | null }[];
}

/** Where a unit goes when the assembly is all the way apart, in mm. */
export interface Step {
  key: string;
  /** The way from where the unit stands to where it goes. The unit that stays has none. */
  by: Vec3;
  /** How far the unit it comes off moves itself: from there, this one goes straight along one axis. */
  from: Vec3;
  /** The middle of the box around the unit where it stands. */
  middle: Vec3;
}

type Axis = 0 | 1 | 2;
const AXES: Axis[] = [0, 1, 2];
/** The other two axes of a line along each axis. */
const ACROSS: Record<Axis, [Axis, Axis]> = { 0: [1, 2], 1: [2, 0], 2: [0, 1] };

/** The lines stand this far apart at least, in mm, and at most so many along the longest side. */
const LINE_STEP_MM = 0.5;
const LINES_MOST = 512;
/** Two units that run into each other by more, such as a thread in its nut, do not stand in each other's way there, in mm. */
const TOUCH_MM = 0.25;
/** Two units this near to each other are fitted to each other: a sliding fit leaves such a gap, in mm. */
const FIT_MM = 0.5;
/** A unit stands in the way of another from this share of the smaller one's lines on, so a grazing edge does not count. */
const GRAZE = 0.02;
/** The room between two units that are apart: this share of the size of the smaller one, within shares of the size of the whole. */
const GAP = 0.25;
const GAP_MOST = 0.08;
const GAP_LEAST = 0.02;
/** How much work is done between two chances for the window to answer. */
const BATCH = 4096;

interface Box {
  min: Vec3;
  max: Vec3;
}

/** One unit's meshes where they stand, with the box around them. */
interface Placed {
  key: string;
  box: Box;
  /** x, y, z of each vertex, by body. */
  bodies: { points: Float64Array; triangles: Uint32Array }[];
}

/** A unit cut by the lines along one axis: where each line of its own patch of the grid goes in and out. */
interface Lines {
  /** The first line across each of the other two axes, and how many. */
  u: number;
  v: number;
  wide: number;
  high: number;
  /** Where each line's crossings start in `at`, then their count. */
  start: Uint32Array;
  /** The crossings along the axis, in order, two for each stretch inside the unit. */
  at: Float32Array;
  /** How many lines go through the unit. */
  hit: number;
}

function* placed({ key, bodies }: Unit): Generator<void, Placed> {
  const box: Box = { min: [Infinity, Infinity, Infinity], max: [-Infinity, -Infinity, -Infinity] };
  const stand: Placed['bodies'] = [];
  for (const { mesh, pose } of bodies) {
    const { positions, triangles } = mesh;
    const points = new Float64Array(positions.length);
    const rows = pose?.rotation;
    for (let i = 0; i < positions.length; i += 3) {
      if (i > 0 && i % (12 * BATCH) === 0) yield;
      const [x, y, z] = [positions[i]!, positions[i + 1]!, positions[i + 2]!];
      for (const a of AXES) {
        const row = rows?.[a];
        const at = row ? row[0] * x + row[1] * y + row[2] * z + pose!.move_mm[a] : [x, y, z][a]!;
        points[i + a] = at;
        if (at < box.min[a]) box.min[a] = at;
        if (at > box.max[a]) box.max[a] = at;
      }
    }
    stand.push({ points, triangles });
  }
  return { key, box, bodies: stand };
}

/** Calls `cross(line across, line up, where)` for each line along `axis` that goes through a triangle of `unit`. */
function* crossings(unit: Placed, axis: Axis, from: Vec3, step: number, cross: (u: number, v: number, at: number) => void): Generator<void> {
  const [U, V] = ACROSS[axis];
  let done = 0;
  for (const { points, triangles } of unit.bodies) {
    for (let t = 0; t + 2 < triangles.length; t += 3) {
      done += 1;
      const [a, b, c] = [3 * triangles[t]!, 3 * triangles[t + 1]!, 3 * triangles[t + 2]!];
      const [ua, va, wa] = [points[a + U]!, points[a + V]!, points[a + axis]!];
      const [ub, vb, wb] = [points[b + U]!, points[b + V]!, points[b + axis]!];
      const [uc, vc, wc] = [points[c + U]!, points[c + V]!, points[c + axis]!];
      const turn = (ub - ua) * (vc - va) - (uc - ua) * (vb - va);
      // Seen edge-on, the triangles beside it take the line.
      if (turn === 0) continue;
      const first = Math.ceil((Math.min(va, vb, vc) - from[V]) / step);
      const last = Math.ceil((Math.max(va, vb, vc) - from[V]) / step);
      for (let row = first; row < last; row += 1) {
        // Few large triangles are as much work as many small ones: what counts is the lines.
        if (done >= BATCH) {
          done = 0;
          yield;
        }
        const v = from[V] + row * step;
        // Where the row goes in and out of the triangle. An edge is always
        // worked out from its lower end, so two triangles beside each other
        // agree on it to the last bit and no line slips through between them.
        let low = Infinity;
        let high = -Infinity;
        const edge = (u0: number, v0: number, u1: number, v1: number) => {
          if (v0 < v === v1 < v) return;
          const at = v0 < v1 || (v0 === v1 && u0 < u1) ? u0 + ((v - v0) / (v1 - v0)) * (u1 - u0) : u1 + ((v - v1) / (v0 - v1)) * (u0 - u1);
          if (at < low) low = at;
          if (at > high) high = at;
        };
        edge(ua, va, ub, vb);
        edge(ub, vb, uc, vc);
        edge(uc, vc, ua, va);
        const end = Math.ceil((high - from[U]) / step);
        for (let column = Math.ceil((low - from[U]) / step); column < end; column += 1) {
          const u = from[U] + column * step;
          const s = ((u - ua) * (vc - va) - (uc - ua) * (v - va)) / turn;
          const r = ((ub - ua) * (v - va) - (u - ua) * (vb - va)) / turn;
          cross(column, row, wa + s * (wb - wa) + r * (wc - wa));
        }
        done += Math.max(end - Math.ceil((low - from[U]) / step), 0) >> 3;
      }
    }
  }
}

/** Cuts `unit` by the lines along `axis`, which start at `from` and stand `step` mm apart. */
function* cut(unit: Placed, axis: Axis, from: Vec3, step: number): Generator<void, Lines> {
  const [U, V] = ACROSS[axis];
  const { min, max } = unit.box;
  const [u, v] = [Math.ceil((min[U] - from[U]) / step), Math.ceil((min[V] - from[V]) / step)];
  const wide = Math.max(Math.ceil((max[U] - from[U]) / step) - u, 0);
  const high = Math.max(Math.ceil((max[V] - from[V]) / step) - v, 0);
  const start = new Uint32Array(wide * high + 1);
  yield* crossings(unit, axis, from, step, (column, row) => {
    const own = (row - v) * wide + column - u + 1;
    start[own] = start[own]! + 1;
  });
  let hit = 0;
  for (let i = 1; i < start.length; i += 1) {
    if (start[i]! > 0) hit += 1;
    start[i] = start[i]! + start[i - 1]!;
  }
  const at = new Float32Array(start[start.length - 1]!);
  const filled = new Uint32Array(wide * high);
  yield* crossings(unit, axis, from, step, (column, row, where) => {
    const line = (row - v) * wide + column - u;
    const first = start[line]!;
    let i = first + filled[line]!;
    filled[line] = filled[line]! + 1;
    for (; i > first && at[i - 1]! > where; i -= 1) at[i] = at[i - 1]!;
    at[i] = where;
  });
  return { u, v, wide, high, start, at, hit };
}

/** What the lines say of two units: how many go through `a` and then `b`, through `b` and then `a`, and where the two touch. */
interface Met {
  after: number;
  before: number;
  touching: number;
}

function meet(a: Lines, b: Lines): Met {
  const met: Met = { after: 0, before: 0, touching: 0 };
  const left = Math.max(a.u, b.u);
  const right = Math.min(a.u + a.wide, b.u + b.wide);
  const top = Math.min(a.v + a.high, b.v + b.high);
  for (let row = Math.max(a.v, b.v); row < top; row += 1) {
    let la = (row - a.v) * a.wide + left - a.u;
    let lb = (row - b.v) * b.wide + left - b.u;
    for (let column = left; column < right; column += 1, la += 1, lb += 1) {
      const a0 = a.start[la]!;
      const a1 = a.start[la + 1]!;
      if (a0 === a1) continue;
      const b0 = b.start[lb]!;
      const b1 = b.start[lb + 1]!;
      if (b0 === b1) continue;
      let after = false;
      let before = false;
      let touching = false;
      // A mesh with a gap may leave a line without its way out: then the stretch ends where it starts.
      for (let i = a0; i < a1; i += 2) {
        const in1 = a.at[i]!;
        const out1 = a.at[Math.min(i + 1, a1 - 1)]!;
        for (let j = b0; j < b1; j += 2) {
          const in2 = b.at[j]!;
          const out2 = b.at[Math.min(j + 1, b1 - 1)]!;
          const between = Math.max(in1, in2) - Math.min(out1, out2);
          if (between <= FIT_MM) touching = true;
          if (between < -TOUCH_MM) continue;
          if (in2 + out2 > in1 + out1) after = true;
          else before = true;
        }
      }
      if (after) met.after += 1;
      if (before) met.before += 1;
      if (touching) met.touching += 1;
    }
  }
  return met;
}

/** One of the six directions: an axis, up or down it. */
interface Way {
  axis: Axis;
  sign: 1 | -1;
}
/** Up comes first, as a part lies on what it is taken from. */
const WAYS: Way[] = ([2, 0, 1] as Axis[]).flatMap((axis): Way[] => [{ axis, sign: 1 }, { axis, sign: -1 }]);

/** How far `box` goes along `way` until it is past `other`, in mm: below 0 when it is past it already. */
function past(box: Box, other: Box, { axis, sign }: Way): number {
  return sign === 1 ? other.max[axis] - box.min[axis] : box.max[axis] - other.min[axis];
}

const shifted = ({ min, max }: Box, by: Vec3): Box => ({
  min: min.map((x, i) => x + by[i]!) as Vec3,
  max: max.map((x, i) => x + by[i]!) as Vec3,
});

/** Whether two boxes are nearer to each other than `gap` along every axis. */
const near = (a: Box, b: Box, gap: number) => AXES.every((i) => a.min[i] < b.max[i] + gap && b.min[i] < a.max[i] + gap);

const sizeOf = ({ min, max }: Box, axis: Axis) => max[axis] - min[axis];

/**
 * How `units` come apart, one step for each. It hands back control often, so
 * that a large assembly does not hold up the window (NF-05).
 */
export function* comeApart(units: Unit[]): Generator<void, Step[]> {
  const all: Placed[] = [];
  for (const unit of units) {
    const own = yield* placed(unit);
    if (own.box.min[0] <= own.box.max[0]) all.push(own);
    yield;
  }
  const n = all.length;
  if (n === 0) return [];

  // The lines start off the round numbers that models are full of, so that few of them run along a face.
  const whole: Box = {
    min: AXES.map((i) => Math.min(...all.map((unit) => unit.box.min[i]))) as Vec3,
    max: AXES.map((i) => Math.max(...all.map((unit) => unit.box.max[i]))) as Vec3,
  };
  const step = Math.max(Math.max(...AXES.map((i) => sizeOf(whole, i))) / LINES_MOST, LINE_STEP_MM);
  const from = whole.min.map((x, i) => x + step * [0.4142, 0.3719, 0.4663][i]!) as Vec3;

  /** By `i * n + j` and axis, the share of the lines on which `j` stands in front of `i` up the axis: down it, `i` stands in front of `j`. */
  const inFront = AXES.map(() => new Float32Array(n * n));
  /** By `i * n + j`, how much the two units touch. */
  const touching = new Float64Array(n * n);
  for (const axis of AXES) {
    const lines: Lines[] = [];
    for (const unit of all) lines.push(yield* cut(unit, axis, from, step));
    for (let i = 0; i < n; i += 1) {
      for (let j = i + 1; j < n; j += 1) {
        const { after, before, touching: contact } = meet(lines[i]!, lines[j]!);
        yield;
        const least = Math.max(Math.min(lines[i]!.hit, lines[j]!.hit), 1);
        inFront[axis]![i * n + j] = after / least;
        inFront[axis]![j * n + i] = before / least;
        touching[i * n + j]! += contact;
        touching[j * n + i]! += contact;
      }
    }
  }
  const blocked = (i: number, j: number, { axis, sign }: Way) => inFront[axis]![sign === 1 ? i * n + j : j * n + i]!;

  // What carries the most others stays, as the chassis of a car does, and of
  // several the largest: the rest comes off it.
  const carried = (i: number) => all.filter((_, j) => touching[i * n + j]! > 0).length;
  const volume = (i: number) => AXES.reduce<number>((product, axis) => product * Math.max(sizeOf(all[i]!.box, axis), step), 1);
  const base = [...all.keys()].reduce((best, i) => (carried(i) - carried(best) || volume(i) - volume(best)) > 0 ? i : best);
  const there = new Set(all.keys());
  const taken: { unit: number; way: Way; off: number }[] = [];
  /** What unit `i` has to get past: the units it touches, else those its box runs into, else the one that stays. */
  const beside = (i: number): number[] => {
    const fitted: number[] = [];
    const close: number[] = [];
    for (const j of there) {
      if (j === i) continue;
      if (touching[i * n + j]! > 0) fitted.push(j);
      if (near(all[i]!.box, all[j]!.box, 0)) close.push(j);
    }
    return fitted.length > 0 ? fitted : close.length > 0 ? close : [base];
  };
  while (there.size > 1) {
    yield;
    let best: { unit: number; way: Way; off: number; clear: boolean; most: number; far: number } | null = null;
    for (const i of there) {
      if (i === base) continue;
      const passed = beside(i);
      let off = passed[0]!;
      for (const j of passed) {
        if (touching[i * n + j]! > touching[i * n + off]!) off = j;
      }
      for (const way of WAYS) {
        let most = 0;
        for (const j of there) {
          if (j !== i) most = Math.max(most, blocked(i, j, way));
        }
        let far = -Infinity;
        for (const j of passed) far = Math.max(far, past(all[i]!.box, all[j]!.box, way));
        const clear = most <= GRAZE;
        // A free way beats a blocked one, and the shortest free way comes
        // first. Where nothing comes off freely, the least blocked goes.
        const better =
          best === null ||
          (clear !== best.clear ? clear : !clear && Math.abs(most - best.most) > GRAZE ? most < best.most : far < best.far - 1e-6);
        if (better) best = { unit: i, way, off, clear, most, far };
      }
    }
    if (!best) break;
    there.delete(best.unit);
    taken.push(best);
  }

  // Put back in the other order, each unit goes past the one it comes off,
  // and on until nothing that is placed already is near.
  const across = (box: Box) => Math.hypot(...AXES.map((i) => sizeOf(box, i)));
  const size = across(whole);
  const steps = new Map<number, Step>();
  const middle = ({ box }: Placed) => box.min.map((x, i) => (x + box.max[i]!) / 2) as Vec3;
  steps.set(base, { key: all[base]!.key, by: [0, 0, 0], from: [0, 0, 0], middle: middle(all[base]!) });
  const stood: { box: Box; gap: number }[] = [{ box: all[base]!.box, gap: 0 }];
  for (const { unit, way, off } of taken.reverse()) {
    yield;
    const own = all[unit]!;
    const { axis, sign } = way;
    const gap = Math.min(Math.max(GAP * across(own.box), GAP_LEAST * size), GAP_MOST * size);
    const start = steps.get(off)!.by;
    const by: Vec3 = [...start];
    const place = () => shifted(own.box, by);
    by[axis] += sign * Math.max(past(place(), shifted(all[off]!.box, start), way) + gap, 0);
    for (;;) {
      const now = place();
      // As far as two units are apart: the smaller gap of the two, so that a screw does not push a large part away.
      const inWay = stood.find((other) => near(now, other.box, Math.min(gap, other.gap || gap)));
      if (!inWay) break;
      by[axis] += sign * (past(now, inWay.box, way) + Math.min(gap, inWay.gap || gap) + 1e-6);
    }
    steps.set(unit, { key: own.key, by, from: start, middle: middle(own) });
    stood.push({ box: place(), gap });
  }
  return [...all.keys()].map((i) => steps.get(i)!);
}

/** How long the window may be kept from answering at a time, in ms (NF-05). */
const SLICE_MS = 8;

/** Runs {@link comeApart} in short slices, or gives `null` once `stale` says that nobody waits for it any more. */
export async function comeApartInSlices(units: Unit[], stale: () => boolean): Promise<Step[] | null> {
  const work = comeApart(units);
  for (;;) {
    const until = performance.now() + SLICE_MS;
    do {
      const { done, value } = work.next();
      if (done) return stale() ? null : value;
    } while (performance.now() < until);
    await new Promise((resolve) => setTimeout(resolve));
    if (stale()) return null;
  }
}
