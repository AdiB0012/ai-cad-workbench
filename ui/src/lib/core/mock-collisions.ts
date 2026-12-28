// Which placed parts run into each other, as the mocked core works it out
// (F-112): on the boxes that stand for the parts. Boxes turned by quarter
// turns stay boxes, so what two of them share is a box too. The app never
// runs this: the geometry worker compares the real shapes.
import { NO_COLLISIONS } from '../collisions';
import { boxFaceNames, boxMesh, mockHandle, placed, type MockBox } from './mock-mesh';
import type { Collision, CollisionSide, CollisionsView, PlaceView, Pose } from './types';

type Vec3 = [number, number, number];

/** Parts this near each other touch, in mm. */
const TOUCH_MM = 0.01;

/** One thing at a place: the part's box, or a bought part's in it. */
interface Item {
  side: Omit<CollisionSide, 'faces'>;
  min: Vec3;
  max: Vec3;
  /** Its six faces, in the order `boxFaceNames` has them, and how it is turned. */
  faces: string[];
  rotation: Pose['rotation'];
}

/** Where each of the six faces of a box looks, in that order: the axis, and which way along it. */
const LOOKS = [[2, -1], [2, 1], [1, -1], [0, 1], [1, 1], [0, -1]] as const;

const map = (f: (i: 0 | 1 | 2) => number): Vec3 => [f(0), f(1), f(2)];
const rounded = (mm: number) => Math.round(mm * 1e6) / 1e6;

/** The face of an item that is nearest to `at`, a point in it or on it. */
function faceAt({ faces, rotation, min, max }: Item, at: Vec3): string[] {
  const off = LOOKS.map(([axis, way]) => {
    const along = [0, 1, 2].find((i) => Math.abs(rotation[i]![axis]!) > 0.5)! as 0 | 1 | 2;
    return Math.abs(at[along] - (rotation[along]![axis]! * way > 0 ? max : min)[along]);
  });
  return [faces[off.indexOf(Math.min(...off))]!];
}

/** What stands at the places: the boxes of the parts `boxes` names. */
function itemsOf(places: PlaceView[], boxes: Map<string, MockBox>): Item[] {
  return places.flatMap(({ place, part, pose }) => {
    const box = boxes.get(part);
    if (!box || !pose) return [];
    const names = boxFaceNames(box.feature).map(([name]) => name!);
    return [
      { side: { place, part, item: null, body: 'main' }, ...placed(box, pose), faces: names, rotation: pose.rotation },
      ...(box.bought ?? []).map(({ item, faces, ...region }) => ({ side: { place, part, item, body: null }, ...placed(region, pose), faces, rotation: pose.rotation })),
    ];
  });
}

/** The collisions slice for the parts at `places`, with `clearance_mm` of air wanted. The shapes of the overlaps go into `files`. */
export function mockCollisions(places: PlaceView[], boxes: Map<string, MockBox>, clearance_mm: number | null, files: Map<string, ArrayBuffer>): CollisionsView {
  if (places.length === 0) return { ...NO_COLLISIONS, clearance_mm };
  const items = itemsOf(places, boxes);
  const findings: Collision[] = [];
  const touching: CollisionsView['touching'] = [];
  const pairs = new Set<string>();
  items.forEach((one, n) => {
    for (const other of items.slice(n + 1)) {
      if (one.side.place === other.side.place) continue;
      const low = map((i) => Math.max(one.min[i], other.min[i]));
      const high = map((i) => Math.min(one.max[i], other.max[i]));
      const size = map((i) => rounded(high[i] - low[i]));
      const gap = rounded(Math.hypot(...size.map((s) => Math.max(-s, 0))));
      if (gap > Math.max(clearance_mm ?? 0, TOUCH_MM)) continue;
      pairs.add(`${one.side.place} ${other.side.place}`);
      const middle = map((i) => rounded((low[i] + high[i]) / 2));
      const [a, b] = [one, other].map((item): CollisionSide => ({ ...item.side, faces: faceAt(item, middle) })) as [CollisionSide, CollisionSide];
      if (size.every((s) => s > TOUCH_MM)) {
        const mesh = mockHandle(`overlap ${low.join()} ${high.join()}`);
        if (!files.has(mesh)) files.set(mesh, boxMesh(low, high));
        const pose = { rotation: [[1, 0, 0], [0, 1, 0], [0, 0, 1]] as [Vec3, Vec3, Vec3], move_mm: [0, 0, 0] as Vec3 };
        const size_mm = [...size].sort((x, y) => y - x) as Vec3;
        findings.push({ a, b, kind: 'overlap', volume_mm3: rounded(size[0] * size[1] * size[2]), size_mm, deep_mm: size_mm[2], at_mm: middle, shape: { mesh, pose }, remedy: null });
      } else if (gap <= TOUCH_MM) {
        touching.push({ a, b });
      } else if (gap < (clearance_mm ?? 0)) {
        // The two points that come nearest, in the middle of what faces each other.
        const from = map((i) => (size[i] < 0 ? (one.max[i] < other.min[i] ? one.max[i] : one.min[i]) : middle[i]));
        const to = map((i) => (size[i] < 0 ? (one.max[i] < other.min[i] ? other.min[i] : other.max[i]) : middle[i]));
        findings.push({ a, b, kind: 'close', gap_mm: gap, from_mm: from, to_mm: to });
      }
    }
  });
  const weight = (c: Collision) => (c.kind === 'close' ? c.gap_mm : -c.volume_mm3);
  return {
    ...NO_COLLISIONS,
    state: 'checked',
    clearance_mm,
    findings: findings.sort((a, b) => (a.kind === b.kind ? weight(a) - weight(b) : a.kind === 'overlap' ? -1 : 1)),
    touching,
    // A place without a pose stands nowhere, so nothing says that it is free.
    not_compared: places.filter((p) => !p.pose).map(({ place, error }) => ({ places: [place], message: error?.detail ?? '' })),
    pair_count: pairs.size,
  };
}
