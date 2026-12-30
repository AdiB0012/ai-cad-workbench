// The form that moves the cuts of a part that prints in pieces (F-803, F-804;
// docs/architecture.md, "Split parts"): what it holds, the call it makes, and
// where each cut lies in the view. Where the app cuts a part by itself, what a
// place such as `length / 2` comes to and which joints fit are the core's
// answers (AD-04). A place that is dragged is a number of the user's own.
import type { Axis3, CutAt, CutWithin, EditCall, JointKind, SplitMeasure, Vec3 } from '../core/types';
import { fieldText, quantityValue } from '../edit/fields';
import { asks } from '../joints/choice';
import { snapped } from '../viewport/section';

/** The most cuts a part takes (Appendix A, 2.51). */
export const MOST_CUTS = 12;

export const AXES: readonly Axis3[] = ['X', 'Y', 'Z'];

/** What the user asks of the joint at a cut. */
export interface JointWish {
  kind: JointKind;
  count?: number;
  screw?: string;
  flip?: boolean;
}

/** One cut as the form holds it. */
export interface CutRow {
  id: string;
  across: Axis3;
  /** Its place along that axis, as the user typed it. */
  at: string;
  /** The sides of earlier cuts it is kept to. Empty for one that goes through all it meets. */
  within: CutWithin[];
  /** `null` while the app picks the joint. */
  joint: JointWish | null;
}

/** The box round the whole part, in mm. */
export interface PartBox {
  min: Vec3;
  max: Vec3;
}

/** The cuts of a part, or those the app proposed, as the form starts with them. */
export function rowsOf(cuts: readonly CutAt[]): CutRow[] {
  return cuts.map(({ id, across, at_mm, within = [], joint, count, screw, flip }) => ({
    id,
    across,
    at: fieldText(at_mm),
    within,
    joint: joint === undefined ? null : { kind: joint, ...(count !== undefined && { count }), ...(screw !== undefined && { screw }), ...(flip && { flip }) },
  }));
}

/** The call that cuts `part` as the form says, or `null` while a cut has no place. With no cuts the part is whole again. */
export function cutsCall(part: string, rows: readonly CutRow[], parameters: readonly string[]): EditCall | null {
  if (rows.some(({ at }) => at.trim() === '')) return null;
  const cuts = rows.map(({ id, across, at, within, joint }) => ({
    id,
    across,
    at_mm: quantityValue(at, parameters),
    ...(within.length > 0 && { within }),
    ...(joint && { joint: joint.kind, ...takes(joint) }),
  }));
  return { tool: 'split_part', input: { part, cuts } };
}

/** What `joint` says beside its kind, as far as that kind takes it. */
function takes({ kind, count, screw, flip }: JointWish): Omit<JointWish, 'kind'> {
  return {
    ...(count !== undefined && asks(kind, 'count') && { count }),
    ...(screw !== undefined && asks(kind, 'screw') && { screw }),
    ...(flip && asks(kind, 'flip') && { flip }),
  };
}

/** `rows` with the app picking every joint: how the pieces lie while the user looks for another one, also where the old one no longer fits. */
export const withoutJoints = (rows: readonly CutRow[]): CutRow[] => rows.map((row) => ({ ...row, joint: null }));

/** `rows` without the cut `id`. A cut that was kept to one side of it goes through both now. */
export function removeCut(rows: readonly CutRow[], id: string): CutRow[] {
  return freed(rows.filter((row) => row.id !== id), id);
}

/** `rows` with the cut `id` across another axis, at `at`. Its sides are other ones then, so no cut is kept to one of them. */
export function turnCut(rows: readonly CutRow[], id: string, across: Axis3, at: string): CutRow[] {
  return freed(rows, id).map((row) => (row.id === id ? { ...row, across, at } : row));
}

const freed = (rows: readonly CutRow[], cut: string): CutRow[] => rows.map((row) => ({ ...row, within: row.within.filter((side) => side.cut !== cut) }));

const along = (axis: Axis3): 0 | 1 | 2 => AXES.indexOf(axis) as 0 | 1 | 2;

/** From where to where the part reaches along `axis`. */
export const reach = ({ min, max }: PartBox, axis: Axis3): [number, number] => [min[along(axis)], max[along(axis)]];

/** The middle of the widest room that the cuts at `places` leave along `axis`, on a step of the handle. */
export function middle(box: PartBox, axis: Axis3, places: readonly number[]): number {
  const [low, high] = reach(box, axis);
  const ends = [low, ...places.filter((at) => at > low && at < high).sort((a, b) => a - b), high];
  let best = 0;
  for (let i = 1; i < ends.length - 1; i += 1) if (ends[i + 1]! - ends[i]! > ends[best + 1]! - ends[best]! + 1e-6) best = i;
  return snapped((ends[best]! + ends[best + 1]!) / 2, [low, high]);
}

/** `rows` with one cut more: across the axis of the last one, or else the longest side of the part, in the middle of the widest piece. */
export function addCut(rows: readonly CutRow[], places: ReadonlyMap<string, number>, box: PartBox): CutRow[] {
  const sizes = AXES.map((axis) => reach(box, axis)).map(([low, high]) => high - low);
  const across = rows.at(-1)?.across ?? AXES[sizes.indexOf(Math.max(...sizes))]!;
  const there = rows.flatMap((row) => (row.across === across && places.has(row.id) ? [places.get(row.id)!] : []));
  let n = 1;
  while (rows.some(({ id }) => id === `c${n}`)) n += 1;
  return [...rows, { id: `c${n}`, across, at: String(middle(box, across, there)), within: [], joint: null }];
}

/**
 * Where each cut lies, in mm along its axis: a number as it is typed, and
 * what the core made of an expression in its last answer. A cut that neither
 * tells is left out.
 */
export function placesOf(rows: readonly CutRow[], made: Pick<SplitMeasure, 'cuts'> | null, parameters: readonly string[]): Map<string, number> {
  const known = new Map(made?.cuts.map((cut) => [cut.id, cut]));
  return new Map(
    rows.flatMap(({ id, at, across }) => {
      const value = quantityValue(at, parameters);
      if (typeof value === 'number') return at.trim() === '' ? [] : [[id, value] as const];
      const cut = known.get(id);
      return cut?.across === across ? [[id, cut.at_mm] as const] : [];
    }),
  );
}

/** The corners of the cut `row` in the box of the part, going round, or `null` for one outside of it. It ends where the cuts it is kept to begin. */
export function planeOf(row: CutRow, rows: readonly CutRow[], places: ReadonlyMap<string, number>, box: PartBox): [Vec3, Vec3, Vec3, Vec3] | null {
  const at = places.get(row.id);
  const [min, max] = [[...box.min] as Vec3, [...box.max] as Vec3];
  for (const { cut, side } of row.within) {
    const other = rows.find(({ id }) => id === cut);
    const edge = places.get(cut);
    if (!other || edge === undefined) continue;
    const i = along(other.across);
    if (side === 'before') max[i] = Math.min(max[i], edge);
    else min[i] = Math.max(min[i], edge);
  }
  const i = along(row.across);
  if (at === undefined || at < min[i] || at > max[i] || min.some((low, k) => low > max[k]!)) return null;
  const [j, k] = [(i + 1) % 3, (i + 2) % 3] as [0 | 1 | 2, 0 | 1 | 2];
  const corner = (u: number, v: number): Vec3 => {
    const point: Vec3 = [0, 0, 0];
    [point[i], point[j], point[k]] = [at, u, v];
    return point;
  };
  return [corner(min[j], min[k]), corner(max[j], min[k]), corner(max[j], max[k]), corner(min[j], max[k])];
}

/** The joint between each two pieces that meet at the cut `id`, as the core made them. */
export const jointsAt = (made: Pick<SplitMeasure, 'joints'> | null, id: string): SplitMeasure['joints'] => made?.joints.filter(({ cut }) => cut === id) ?? [];

/** The cuts of `made` as the tool takes them: what the app proposed, for the user to go on from. */
export const proposed = ({ cuts }: Pick<SplitMeasure, 'cuts'>): CutRow[] => rowsOf(cuts.map(({ id, across, at_mm, within }) => ({ id, across, at_mm, ...(within && { within }) })));
