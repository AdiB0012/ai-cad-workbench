// Several parts on one plate in the mocked core (F-511), after
// crates/acw-app/src/build_plates.rs, crates/acw-tools/src/plates.rs and
// crates/acw-print/src/packing.rs: a part is one box, and the pieces go down
// one after the other, the longest first. The core tries more orders, so it
// may need a plate less.
import { isMade } from '../references';
import type { MockBox } from './mock-mesh';
import type { BuildPlatesView, BuildPlateView, InSlicer, OnPlate, PartView, PieceId, PlateArea, Pose, TargetView, Vec3 } from './types';

/** A piece where it lies: the middle of its box, and its turn about Z. */
export interface MockPiece extends PieceId {
  x: number;
  y: number;
  turn: number;
}

/** A build plate as plates.json keeps it. */
export interface MockBuildPlate {
  number: number;
  locked: boolean;
  pieces: MockPiece[];
}

/** What laying parts out needs to know of the model. */
export interface Laying {
  parts: PartView[];
  /** How each part lies on a plate of its own. */
  alone: OnPlate[];
  boxes: Map<string, MockBox>;
  /** Whether a part prints with supports. */
  supports: (part: string) => boolean;
}

/** How a tool answers: the plates it leaves and what it measured, or why it refuses. */
type Answer = { plates: MockBuildPlate[]; measure: Record<string, unknown> } | { field: string; message: string; part?: string };

const APART_MM = 6;
const SUPPORT_REACH_MM = 12;
/** What a part keeps to a zone, and the least a slicer takes there. */
const ZONE_APART_MM = 1;
const HAIR_MM = 0.01;
/** A part may grow by this much before two pieces count as too near. */
const PLAY_MM = 0.5;
/** A slicer may move a plate by this much before anyone says so. */
const MOVED_MM = 0.1;
const NOISE = 1e-6;

type Two = [number, number];
interface Rect {
  low: Two;
  high: Two;
}
/** A part as it lies: its box on the plate, and what it keeps free around it. */
interface Laid {
  size: Two;
  reach: number;
  target: string;
  plate: PlateArea;
}

const targetOf = ({ parts }: Laying, part: string): string | null => {
  const made = parts.find((p) => p.id === part)?.made_for;
  return made?.target ? made.name : null;
};

function laidOf(laying: Laying, part: string): Laid | null {
  const on = laying.alone.find((o) => o.part === part);
  const box = laying.boxes.get(part);
  const target = targetOf(laying, part);
  if (!on?.pose || !box || target === null) return null;
  const { low, high } = boxOf(box, on.pose);
  const size: Two = [high[0]! - low[0]!, high[1]! - low[1]!];
  if (high[2]! - low[2]! > on.plate.height_mm + NOISE) return null;
  return { size, reach: laying.supports(part) ? SUPPORT_REACH_MM : APART_MM / 2, target, plate: on.plate };
}

/** The box around `box` as `pose` stands it. */
function boxOf(box: MockBox, { rotation, move_mm }: Pose): { low: number[]; high: number[] } {
  const corners = [0, 1, 2, 3, 4, 5, 6, 7].map((n) => {
    const at = [0, 1, 2].map((i) => ((n >> i) & 1 ? box.max[i]! : box.min[i]!));
    return rotation.map((row, i) => row.reduce((sum, c, j) => sum + c * at[j]!, move_mm[i]!));
  });
  return { low: [0, 1, 2].map((i) => Math.min(...corners.map((c) => c[i]!))), high: [0, 1, 2].map((i) => Math.max(...corners.map((c) => c[i]!))) };
}

const across = (size: Two, turn: number): Two => (turn % 180 === 90 ? [size[1], size[0]] : size);
const rectAt = ([x, y]: Two, [w, d]: Two): Rect => ({ low: [x - w / 2, y - d / 2], high: [x + w / 2, y + d / 2] });
/** Whether two boxes are nearer than `apart` along both axes. */
const meet = (a: Rect, b: Rect, apart: number) => [0, 1].every((i) => a.low[i]! < b.high[i]! + apart - NOISE && b.low[i]! < a.high[i]! + apart - NOISE);

interface Lying {
  rect: Rect;
  reach: number;
}

/** Whether a box is past the plate's edge or nearer than `apart` to a zone. */
function outside(rect: Rect, { size_mm, edge_margin_mm: edge, zones }: PlateArea, apart: number): boolean {
  const past = [0, 1].some((i) => rect.low[i]! < edge - NOISE || rect.high[i]! > size_mm[i]! - edge + NOISE);
  return past || zones.some((zone) => meet(rect, { low: zone.min_mm, high: zone.max_mm }, apart));
}

/** The places worth trying for a box of `size`: beside each other piece and each zone, at the plate's edges, and at `wish`. */
function places({ size, reach }: { size: Two; reach: number }, plate: PlateArea, others: Lying[], wish: Two | null): Two[] {
  const near = [...others.map(({ rect, reach: own }) => ({ rect, apart: own + reach })), ...plate.zones.map((z) => ({ rect: { low: z.min_mm, high: z.max_mm }, apart: ZONE_APART_MM }))];
  const [xs, ys] = [0, 1].map((i) => {
    const [from, to] = [plate.edge_margin_mm + size[i]! / 2, plate.size_mm[i]! - plate.edge_margin_mm - size[i]! / 2];
    const at = near.flatMap(({ rect, apart }) => [rect.high[i]! + apart + size[i]! / 2, rect.low[i]! - apart - size[i]! / 2]);
    return [...at, from, to, ...(wish ? [Math.min(Math.max(wish[i]!, from), to)] : [])].filter((v) => v >= from - NOISE && v <= to + NOISE);
  }) as [number[], number[]];
  const free = (at: Two) => {
    const rect = rectAt(at, size);
    return !outside(rect, plate, ZONE_APART_MM) && !others.some((other) => meet(rect, other.rect, other.reach + reach));
  };
  return xs.flatMap((x) => ys.map((y): Two => [x, y])).filter(free);
}

const firstBy = <T>(all: T[], key: (one: T) => number[]): T | null =>
  all.reduce<T | null>((best, one) => {
    if (best === null) return one;
    const [a, b] = [key(one), key(best)];
    const at = a.findIndex((v, i) => Math.abs(v - b[i]!) > NOISE);
    return at !== -1 && a[at]! < b[at]! ? one : best;
  }, null);

/** The plates without what lies there no more: a part that is gone, or made for something else than most on its plate. */
export function standing(plates: MockBuildPlate[], laying: Laying): (MockBuildPlate & { target: string })[] {
  return plates.flatMap((plate) => {
    const targets = plate.pieces.flatMap(({ part }) => targetOf(laying, part) ?? []);
    const count = (target: string) => targets.filter((t) => t === target).length;
    const target = [...new Set(targets)].sort((a, b) => count(b) - count(a) || a.localeCompare(b))[0];
    if (target === undefined) return [];
    return [{ ...plate, target, pieces: plate.pieces.filter(({ part }) => targetOf(laying, part) === target) }];
  });
}

function lyingOn(pieces: MockPiece[], laying: Laying): Lying[] {
  return pieces.flatMap(({ part, x, y, turn }) => {
    const laid = laidOf(laying, part);
    return laid ? [{ rect: rectAt([x, y], across(laid.size, turn)), reach: laid.reach }] : [];
  });
}

/** The free place nearest `wish` beside `others`, with the first of `turns` that has one. */
function freeSpot({ size, reach, plate }: Laid, others: MockPiece[], laying: Laying, wish: Two, turns: number[]): Omit<MockPiece, 'part' | 'copy'> | null {
  for (const turn of turns) {
    const free = places({ size: across(size, turn), reach }, plate, lyingOn(others, laying), wish);
    const at = firstBy(free, ([x, y]) => [Math.hypot(x - wish[0], y - wish[1]), x, y]);
    if (at) return { x: at[0], y: at[1], turn };
  }
  return null;
}

const freeNumber = (taken: number[]) => {
  let number = 1;
  while (taken.includes(number)) number += 1;
  return number;
};
const freeCopy = (plates: MockBuildPlate[], part: string) => freeNumber(plates.flatMap((p) => p.pieces).filter((p) => p.part === part).map((p) => p.copy));

function kept(plates: MockBuildPlate[]): MockBuildPlate[] {
  return plates
    .filter((plate) => plate.pieces.length > 0)
    .map(({ number, locked, pieces }) => ({ number, locked, pieces: [...pieces].sort((a, b) => a.part.localeCompare(b.part) || a.copy - b.copy) }))
    .sort((a, b) => a.number - b.number);
}

const counted = (plates: MockBuildPlate[], laying: Laying) =>
  standing(plates, laying).map(({ number, target, pieces }) => ({ plate: number, target, piece_count: pieces.length }));

/** `arrange_plates`: `pieces` on plates of their own, beside the locked ones, or beside every one with `keep_plates`. */
export function mockArrange(
  input: { pieces: { part: string; count: number }[]; keep_plates?: boolean },
  before: MockBuildPlate[],
  laying: Laying,
): Answer {
  const plates: MockBuildPlate[] = standing(before, laying).filter((plate) => plate.locked || input.keep_plates);
  const left: { part: string; count: number }[] = [];
  const all = input.pieces.flatMap(({ part, count }) => Array.from({ length: count }, () => ({ part, laid: laidOf(laying, part) })));
  const long = ({ laid }: (typeof all)[number]) => Math.max(...(laid?.size ?? [0]));
  const fresh: MockBuildPlate[] = [];
  const beside = ({ part, laid }: (typeof all)[number]): boolean =>
    plates.some((plate) => {
      const suits = laid && !plate.locked && targetOf(laying, plate.pieces[0]!.part) === laid.target;
      const spot = suits ? freeSpot(laid, plate.pieces, laying, [0, 0], [0, 90]) : null;
      if (spot) plate.pieces.push({ part, copy: freeCopy(plates, part), ...spot });
      return spot !== null;
    });
  for (const { part, laid } of all.filter((piece) => !beside(piece)).sort((a, b) => long(b) - long(a))) {
    const on = (others: MockPiece[]): MockPiece | null => {
      if (!laid) return null;
      const tried = [0, 90].flatMap((turn) => {
        const size = across(laid.size, turn);
        const at = firstBy(places({ size, reach: laid.reach }, laid.plate, lyingOn(others, laying), null), ([x, y]) => [y, x]);
        return at ? [{ part, copy: 0, x: at[0], y: at[1], turn, end: at[1] + size[1] / 2 }] : [];
      });
      const best = firstBy(tried, ({ end, x }) => [end, x]);
      return best && { part, copy: 0, x: best.x, y: best.y, turn: best.turn };
    };
    const room = fresh.filter((plate) => targetOf(laying, plate.pieces[0]!.part) === laid?.target).map((plate) => ({ plate, piece: on(plate.pieces) })).find(({ piece }) => piece !== null);
    const alone = room ? null : on([]);
    if (room) room.plate.pieces.push(room.piece!);
    else if (alone) fresh.push({ number: freeNumber([...plates, ...fresh].map((p) => p.number)), locked: false, pieces: [alone] });
    else {
      const same = left.find((l) => l.part === part);
      if (same) same.count += 1;
      else left.push({ part, count: 1 });
    }
  }
  for (const plate of fresh) {
    middle(plate, laying);
    plates.push(plate);
    for (const piece of plate.pieces) piece.copy = freeCopy(plates, piece.part);
  }
  return { plates: kept(plates), measure: { plates: counted(plates, laying), left } };
}

/** How far what lies on a plate is from its middle, as one: a slicer moves it there. */
const toMiddle = (rects: Rect[], area: PlateArea): Two =>
  [0, 1].map((i) => (area.size_mm[i]! - Math.min(...rects.map((r) => r.low[i]!)) - Math.max(...rects.map((r) => r.high[i]!))) / 2) as Two;
const movedBy = ({ low, high }: Rect, [dx, dy]: Two): Rect => ({ low: [low[0] + dx, low[1] + dy], high: [high[0] + dx, high[1] + dy] });

/** Where a slicer moves the pieces of a plate, and what then lies where the printer cannot print. */
function inSlicer(pieces: MockPiece[], laying: Laying, area: PlateArea): InSlicer | null {
  const all = pieces.map(({ part, copy, ...at }) => ({ id: { part, copy }, rect: lyingOn([{ part, copy, ...at }], laying)[0]?.rect }));
  const rects = all.flatMap(({ rect }) => rect ?? []);
  const by = toMiddle(rects, area).map((v) => Math.round(v * 100) / 100) as Two;
  if (rects.length < all.length || by.every((v) => Math.abs(v) < MOVED_MM)) return null;
  return { move_mm: by, in_the_way: all.filter(({ rect }) => outside(movedBy(rect!, by), area, HAIR_MM)).map(({ id }) => id) };
}

/** Moves what lies on `plate` to its middle, as one, unless a zone is in the way. */
function middle(plate: MockBuildPlate, laying: Laying): void {
  const area = laidOf(laying, plate.pieces[0]!.part)!.plate;
  const rects = lyingOn(plate.pieces, laying).map(({ rect }) => rect);
  const [dx, dy] = toMiddle(rects, area);
  if (rects.some((rect) => outside(movedBy(rect, [dx, dy]), area, ZONE_APART_MM))) return;
  for (const piece of plate.pieces) {
    piece.x += dx;
    piece.y += dy;
  }
}

export interface ChangePlates {
  place?: { part: string; copy?: number; plate?: number; at_mm?: Two; turn_deg?: number };
  take_off?: PieceId[];
  lock?: { plate: number; locked: boolean };
}

/** `change_plates`. */
export function mockChangePlates(input: ChangePlates, before: MockBuildPlate[], laying: Laying): Answer {
  const plates: MockBuildPlate[] = standing(before, laying).map(({ number, locked, pieces }) => ({ number, locked, pieces }));
  const holding = (id: PieceId) => plates.find((plate) => plate.pieces.some((p) => p.part === id.part && p.copy === id.copy));
  const without = (id: PieceId) => plates.forEach((plate) => (plate.pieces = plate.pieces.filter((p) => p.part !== id.part || p.copy !== id.copy)));
  const lockedOut = (field: string, plate: MockBuildPlate | undefined) => (plate?.locked ? { field, message: `plate ${plate.number} is locked; unlock it first` } : null);
  const done = (placed?: Record<string, unknown>): Answer => ({ plates: kept(plates), measure: { plates: counted(plates, laying), ...(placed ? { placed } : {}) } });
  if (input.lock) {
    const plate = plates.find((p) => p.number === input.lock!.plate);
    if (!plate) return { field: 'lock.plate', message: `there is no plate ${input.lock.plate}` };
    plate.locked = input.lock.locked;
    return done();
  }
  if (input.take_off) {
    for (const [n, id] of input.take_off.entries()) {
      const plate = holding(id);
      const why = plate ? lockedOut(`take_off[${n}]`, plate) : { field: `take_off[${n}]`, message: `piece ${id.copy} of ${id.part} lies on no plate` };
      if (why) return why;
      without(id);
    }
    return done();
  }
  const { part, copy, plate: to, at_mm, turn_deg } = input.place!;
  const laid = laidOf(laying, part);
  if (!laid) return { field: 'place.part', message: `${part} fits no plate of its printer as it lies`, part };
  const id = { part, copy: copy ?? freeCopy(plates, part) };
  const from = holding(id);
  const was = from?.pieces.find((p) => p.part === id.part && p.copy === id.copy);
  if (copy !== undefined && !from) return { field: 'place.copy', message: `piece ${copy} of ${part} lies on no plate`, part };
  const held = lockedOut('place.plate', from);
  if (held) return held;
  without(id);
  const spot = (plate: MockBuildPlate): MockPiece | null => {
    const stays = from?.number === plate.number ? was : undefined;
    const wish = at_mm ?? (stays ? ([stays.x, stays.y] as Two) : (laid.plate.size_mm.map((v) => v / 2) as Two));
    const turn = turn_deg ?? was?.turn ?? 0;
    const at = freeSpot(laid, plate.pieces, laying, wish, turn_deg === undefined ? [turn, (turn + 90) % 360] : [turn]);
    return at && { ...id, ...at };
  };
  const empty = (number: number): MockBuildPlate => ({ number, locked: false, pieces: [] });
  const suits = (plate: MockBuildPlate) => plate.pieces.length > 0 && targetOf(laying, plate.pieces[0]!.part) === laid.target;
  const wanted = to ?? from?.number;
  let plate: MockBuildPlate;
  if (wanted !== undefined) {
    plate = plates.find((p) => p.number === wanted) ?? empty(wanted);
    const why = lockedOut('place.plate', plate);
    if (why) return why;
    if (plate.pieces.length > 0 && !suits(plate)) return { field: 'place.plate', message: `plate ${wanted} is made for another printer or material than ${part}`, part };
  } else plate = plates.find((p) => !p.locked && suits(p) && spot(p) !== null) ?? empty(freeNumber(plates.filter((p) => p.pieces.length > 0).map((p) => p.number)));
  const piece = spot(plate);
  if (!piece) return plate.pieces.length > 0 ? { field: 'place.plate', message: `plate ${plate.number} has no room for ${part}`, part } : { field: 'place.part', message: `${part} fits no plate of its printer as it lies`, part };
  plate.pieces.push(piece);
  if (!plates.includes(plate)) plates.push(plate);
  return done({ plate: plate.number, copy: piece.copy, at_mm: [piece.x, piece.y], turn_deg: piece.turn });
}

/** `pose` turned by `deg` about the plate's middle, and its middle moved to `at`. */
function movedTo(pose: Pose, { size_mm }: PlateArea, deg: number, at: Two): Pose {
  const [cos, sin] = [[1, 0], [0, 1], [-1, 0], [0, -1]][deg / 90] as Two;
  const [a, b, up] = pose.rotation;
  const [x, y, z] = pose.move_mm;
  const [dx, dy] = [x - size_mm[0] / 2, y - size_mm[1] / 2];
  const mix = (one: Vec3, other: Vec3, c: number, s: number) => one.map((v, i) => c * v + s * other[i]!) as Vec3;
  return { rotation: [mix(a, b, cos, -sin), mix(a, b, sin, cos), up], move_mm: [cos * dx - sin * dy + at[0], sin * dx + cos * dy + at[1], z] };
}

/** What stands on a plate and how, for its file's name. */
export function mockPlateKey(plate: MockBuildPlate, versionOf: (part: string) => string): string {
  return JSON.stringify(plate.pieces.map(({ part, x, y, turn }) => [versionOf(part), x, y, turn]));
}

/** The build_plates slice. `prepared` holds the keys of the plates whose file is written. */
export function mockBuildPlates(
  plates: MockBuildPlate[],
  laying: Laying,
  { stands, building, versionOf, prepared }: { stands: string[]; building: (part: string) => boolean; versionOf: (part: string) => string; prepared: ReadonlySet<string> },
): BuildPlatesView {
  const now = standing(plates, laying);
  const pieces = (part: string, which: (plate: MockBuildPlate) => boolean = () => true) =>
    now.filter(which).flatMap((plate) => plate.pieces).filter((piece) => piece.part === part).length;
  const view = now.map((plate): BuildPlateView => {
    const { made_for } = laying.parts.find((p) => p.id === plate.pieces[0]!.part)!;
    const area = laying.alone.find((o) => o.part === plate.pieces[0]!.part)!.plate;
    const shown = plate.pieces.map((piece) => {
      const laid = laidOf(laying, piece.part);
      const pose = laying.alone.find((o) => o.part === piece.part)?.pose;
      const id = { part: piece.part, copy: piece.copy };
      const at_mm: Two = [piece.x, piece.y];
      if (!laid || !pose) return { ...id, at_mm, size_mm: null, turn_deg: piece.turn, pose: null, supports: null, in_the_way: [] };
      const size_mm = across(laid.size, piece.turn);
      const rect = rectAt(at_mm, size_mm);
      const others = plate.pieces.filter((p) => p !== piece).flatMap((p) => lyingOn([p], laying).map((lying) => ({ piece: { part: p.part, copy: p.copy }, ...lying })));
      const hits = others.filter((o) => meet(rect, o.rect, 0));
      const near = others.filter((o) => !hits.includes(o) && meet(rect, o.rect, o.reach + laid.reach - PLAY_MM));
      return {
        ...id,
        at_mm,
        size_mm,
        turn_deg: piece.turn,
        pose: movedTo(pose, laid.plate, piece.turn, at_mm),
        supports: laying.supports(piece.part),
        in_the_way: [
          ...(outside(rect, laid.plate, HAIR_MM) ? [{ what: 'plate' as const, piece: null }] : []),
          ...hits.map((o) => ({ what: 'piece' as const, piece: o.piece })),
          ...near.map((o) => ({ what: 'too_near' as const, piece: o.piece })),
        ],
      };
    });
    const waits = shown.some(({ part }) => building(part));
    return {
      number: plate.number,
      locked: plate.locked,
      target: structuredClone(made_for!.target as TargetView),
      plate: area,
      pieces: shown,
      supports: waits ? null : shown.some(({ part }) => laying.supports(part)),
      printable: waits ? null : shown.every((p) => p.pose !== null && !p.in_the_way.some(({ what }) => what !== 'too_near')),
      prepared: prepared.has(mockPlateKey(plate, versionOf)),
      in_slicer: inSlicer(plate.pieces, laying, area),
    };
  });
  const parts = laying.parts
    .filter((part) => targetOf(laying, part.id) !== null && isMade(part))
    .map((part) => {
      const needed = Math.max(1, stands.filter((id) => id === part.id).length);
      const good = part.prints.filter((print) => print.result === 'ok' && print.test_piece === null && !print.outdated).reduce((sum, print) => sum + (print.pieces ?? needed), 0);
      return { part: part.id, needed, printed: Math.min(needed, good), on_plates: pieces(part.id) };
    });
  const ready = (id: string) => !['planned', 'modeled'].includes(laying.parts.find((p) => p.id === id)!.lifecycle.status);
  return {
    plates: view,
    parts,
    to_arrange: parts
      .map(({ part, needed, printed }) => ({ part, count: needed - printed - pieces(part, (plate) => plate.locked) }))
      .filter(({ part, count }) => count > 0 && ready(part)),
  };
}
