// Which placed parts run into each other, as the mocked core works it out
// (F-112): on the boxes that stand for the parts. Boxes turned by quarter
// turns stay boxes, so what two of them share is a box too. The app never
// runs this: the geometry worker compares the real shapes.
import { boxFaceNames, boxMesh, mockHandle, placed, type MockBox } from './mock-mesh';
import type { Collision, CollisionSide, CollisionsView, PlaceView } from './types';

type Vec3 = [number, number, number];

export const NO_COLLISIONS: CollisionsView = {
  state: 'nothing',
  clearance_mm: null,
  findings: [],
  touching: [],
  not_compared: [],
  pair_count: 0,
  waiting_count: 0,
  waiting_parts: [],
};

/** Parts this near each other touch, in mm. */
const TOUCH_MM = 0.01;

/** One thing at a place: the part's box, or a bought part's in it. */
interface Item {
  side: Omit<CollisionSide, 'faces'>;
  min: Vec3;
  max: Vec3;
  faces: string[];
}

const map = (f: (i: 0 | 1 | 2) => number): Vec3 => [f(0), f(1), f(2)];
const rounded = (mm: number) => Math.round(mm * 1e6) / 1e6;

/** The faces of an item that look at `at` from the side: the mocked parts have only six to name. */
function faceAt({ faces, min, max }: Item, at: Vec3): string[] {
  const off = [at[2] - min[2], max[2] - at[2], at[1] - min[1], max[0] - at[0], max[1] - at[1], at[0] - min[0]].map(Math.abs);
  return [faces[off.indexOf(Math.min(...off))]!];
}

/** What stands at the places: the boxes of the parts `boxes` names. */
function itemsOf(places: PlaceView[], boxes: Map<string, MockBox>): Item[] {
  return places.flatMap(({ place, part, pose }) => {
    const box = boxes.get(part);
    if (!box || !pose) return [];
    const names = boxFaceNames(box.feature).map(([name]) => name!);
    return [
      { side: { place, part, item: null }, ...placed(box, pose), faces: names },
      ...(box.bought ?? []).map(({ item, faces, ...region }) => ({ side: { place, part, item }, ...placed(region, pose), faces })),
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
        findings.push({ a, b, kind: 'overlap', volume_mm3: rounded(size[0] * size[1] * size[2]), size_mm: [...size].sort((x, y) => y - x) as Vec3, at_mm: middle, shape: { mesh, pose } });
      } else if (gap <= TOUCH_MM) {
        touching.push({ a, b });
      } else {
        // The two points that come nearest, in the middle of what faces each other.
        const from = map((i) => (size[i] < 0 ? (one.max[i] < other.min[i] ? one.max[i] : one.min[i]) : middle[i]));
        const to = map((i) => (size[i] < 0 ? (one.max[i] < other.min[i] ? other.min[i] : other.max[i]) : middle[i]));
        findings.push({ a, b, kind: 'close', gap_mm: gap, from_mm: from, to_mm: to });
      }
    }
  });
  const weight = (c: Collision) => (c.kind === 'overlap' ? -c.volume_mm3 : c.gap_mm);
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
