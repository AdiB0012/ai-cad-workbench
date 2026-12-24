import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import type { Pose } from '../core';
import { boxMesh } from '../core/mock-mesh';
import { comeApart, comeApartInSlices, type Step, type Unit, type Vec3 } from './explode';
import { parseMesh, type ParsedMesh } from './mesh';

type Block = [Vec3, Vec3];

/** A unit of blocks, each from its lowest corner to its highest. */
function unit(key: string, blocks: Block[], pose: Pose | null = null): Unit {
  const [[min, max], ...more] = blocks as [Block, ...Block[]];
  return { key, bodies: [{ mesh: parseMesh(boxMesh(min, max, more)), pose }] };
}

const at = (x: number, y: number, z: number): Pose => ({ rotation: [[1, 0, 0], [0, 1, 0], [0, 0, 1]], move_mm: [x, y, z] });

function run(units: Unit[]): Step[] {
  const work = comeApart(units);
  for (;;) {
    const { done, value } = work.next();
    if (done) return value;
  }
}

const byKey = (steps: Step[]) => Object.fromEntries(steps.map((step) => [step.key, step.by]));

/** The box around `unit` once it is apart. */
function boxOf({ key, bodies }: Unit, steps: Step[]): [Vec3, Vec3] {
  const by = steps.find((step) => step.key === key)!.by;
  const min: Vec3 = [Infinity, Infinity, Infinity];
  const max: Vec3 = [-Infinity, -Infinity, -Infinity];
  for (const { mesh, pose } of bodies) {
    for (let i = 0; i < mesh.positions.length; i += 3) {
      const point = [0, 1, 2].map((a) => mesh.positions[i + a]!);
      for (const a of [0, 1, 2]) {
        const row = pose?.rotation[a];
        const x = (row ? row[0] * point[0]! + row[1] * point[1]! + row[2] * point[2]! + pose!.move_mm[a]! : point[a]!) + by[a]!;
        min[a] = Math.min(min[a]!, x);
        max[a] = Math.max(max[a]!, x);
      }
    }
  }
  return [min, max];
}

/** The pairs of `units` that do not stand free of each other. */
function together(units: Unit[], steps: Step[]): string[] {
  const boxes = units.map((u) => boxOf(u, steps));
  return units.flatMap((a, i) =>
    units.slice(i + 1).flatMap((b, k) => {
      const [[min1, max1], [min2, max2]] = [boxes[i]!, boxes[i + 1 + k]!];
      const free = [0, 1, 2].some((x) => min1[x]! > max2[x]! + 0.1 || min2[x]! > max1[x]! + 0.1);
      return free ? [] : [`${a.key} and ${b.key}`];
    }),
  );
}

/** A tub, open at the top. */
const tub = (wide: number, deep: number, high: number): Block[] => [
  [[-wide, -deep, 0], [wide, deep, 2]],
  [[-wide, -deep, 2], [-wide + 2, deep, high]],
  [[wide - 2, -deep, 2], [wide, deep, high]],
  [[-wide + 2, -deep, 2], [wide - 2, -deep + 2, high]],
  [[-wide + 2, deep - 2, 2], [wide - 2, deep, high]],
];

describe('how an assembly comes apart (F-109)', () => {
  it('leaves the largest unit where it is, and moves nothing that stands alone', () => {
    expect(run([])).toEqual([]);
    const steps = run([unit('plate', [[[0, 0, 0], [100, 60, 5]]])]);
    expect(steps).toEqual([{ key: 'plate', by: [0, 0, 0], from: [0, 0, 0], middle: [50, 30, 2.5] }]);
  });

  it('takes a battery out of its tub through the open top, though the floor is nearer', () => {
    const steps = run([unit('battery', [[[-37, -17, 2], [37, 17, 38]]]), unit('tub', tub(40, 20, 40))]);
    const { battery, tub: stays } = byKey(steps);
    expect(stays).toEqual([0, 0, 0]);
    expect(battery!.slice(0, 2)).toEqual([0, 0]);
    // Out of the tub, whose wall ends at 40 mm, and off it.
    expect(battery![2]).toBeGreaterThan(38);
  });

  it('takes a cover off first, and then what it covers', () => {
    const cover = unit('cover', [[[-40, -20, 40], [40, 20, 43]]]);
    const units = [unit('battery', [[[-37, -17, 2], [37, 17, 38]]]), unit('tub', tub(40, 20, 40)), cover];
    const steps = run(units);
    // The battery stands over the tub, and the cover over the battery.
    expect(boxOf(units[0]!, steps)[0][2]).toBeGreaterThan(40);
    expect(boxOf(cover, steps)[0][2]).toBeGreaterThan(boxOf(units[0]!, steps)[1][2]);
    expect(together(units, steps)).toEqual([]);
  });

  it('pulls the wheels off the axles of a chassis along them, one to each side', () => {
    const ring = (y: number): Block[] => [
      [[-30, y, -30], [30, y + 20, -3.2]],
      [[-30, y, 3.2], [30, y + 20, 30]],
      [[-30, y, -3.2], [-3.2, y + 20, 3.2]],
      [[3.2, y, -3.2], [30, y + 20, 3.2]],
    ];
    const units = [
      unit('left', ring(65)),
      unit('right', ring(-85)),
      unit('chassis', [[[-150, -50, 3], [150, 50, 60]], [[-3, -90, -3], [3, 90, 3]]]),
    ];
    const steps = run(units);
    const { left, right } = byKey(steps);
    expect([left![0], left![2]]).toEqual([0, 0]);
    expect([right![0], right![2]]).toEqual([0, 0]);
    expect(left![1]).toBeGreaterThan(0);
    expect(right![1]).toBeCloseTo(-left![1]);
    expect(together(units, steps)).toEqual([]);
  });

  it('pulls a pin out of a real hole, whichever way the plate stands', () => {
    const mesh: ParsedMesh = parseMesh(new Uint8Array(readFileSync(new URL('./fixtures/plate-with-hole.bin', import.meta.url))).buffer);
    const box = boxOf({ key: 'plate', bodies: [{ mesh, pose: null }] }, [{ key: 'plate', by: [0, 0, 0], from: [0, 0, 0], middle: [0, 0, 0] }]);
    // The hole goes through the middle of the plate.
    const [cx, cy] = [(box[0][0] + box[1][0]) / 2, (box[0][1] + box[1][1]) / 2];
    const pin = parseMesh(boxMesh([cx - 1, cy - 1, box[0][2] - 3], [cx + 1, cy + 1, box[1][2] + 1]));
    const upright: Pose = { rotation: [[1, 0, 0], [0, 0, -1], [0, 1, 0]], move_mm: [10, 0, 0] };
    for (const [pose, axis] of [[null, 2], [upright, 1]] as const) {
      const steps = run([{ key: 'plate', bodies: [{ mesh, pose }] }, { key: 'pin', bodies: [{ mesh: pin, pose }] }]);
      const by = byKey(steps).pin!;
      expect(by.map((x) => x !== 0)).toEqual([0, 1, 2].map((a) => a === axis));
    }
  });

  it('is not held back by a thread that runs into its nut', () => {
    const nut: Block[] = [
      [[-3, -3, 0], [3, -1.4, 3]],
      [[-3, 1.4, 0], [3, 3, 3]],
      [[-3, -1.4, 0], [-1.4, 1.4, 3]],
      [[1.4, -1.4, 0], [3, 1.4, 3]],
    ];
    const units = [
      unit('nut', nut),
      unit('screw', [[[-1.5, -1.5, 0], [1.5, 1.5, 10]], [[-3, -3, 10], [3, 3, 13]]]),
      unit('plate', [[[-20, -20, 3], [20, -1.7, 10]], [[-20, 1.7, 3], [20, 20, 10]], [[-20, -1.7, 3], [-1.7, 1.7, 10]], [[1.7, -1.7, 3], [20, 1.7, 10]]]),
    ];
    const { nut: down, screw: up } = byKey(run(units));
    expect(down![2]).toBeLessThan(0);
    expect(up![2]).toBeGreaterThan(0);
    expect([down![0], down![1], up![0], up![1]]).toEqual([0, 0, 0, 0]);
  });

  it('sets ten parts of a car free of each other, and each moves with what it comes off', () => {
    const wheel: Block[] = [[[-30, -12, -30], [30, 12, 30]]];
    const units = [
      unit('chassis', tub(180, 40, 45)),
      ...([['fl', 120, 70], ['fr', 120, -70], ['rl', -120, 70], ['rr', -120, -70]] as const).map(([key, x, y]) => unit(key, wheel, at(x, y, 20))),
      unit('battery', [[[-60, -20, 2], [60, 20, 30]]]),
      unit('motor', [[[-150, -18, 2], [-100, 18, 38]]]),
      unit('nose', [[[180, -20, 10], [260, 20, 30]]]),
      unit('cover', [[[-180, -40, 45], [180, 40, 60]]]),
      unit('wing', [[[-180, -60, 60], [-140, 60, 90]]]),
    ];
    const steps = run(units);
    expect(together(units, steps)).toEqual([]);
    const { cover, wing, battery, motor, nose } = byKey(steps);
    // The wing stands on the cover: it goes up with it, and then off it.
    expect(wing![2]).toBeGreaterThan(cover![2]);
    expect(steps.find((s) => s.key === 'wing')!.from).toEqual(cover);
    expect(battery![2]).toBeGreaterThan(0);
    expect(motor![2]).toBeGreaterThan(0);
    expect(nose![0]).toBeGreaterThan(0);
    // The same model comes apart the same way each time (NF-09).
    expect(run(units)).toEqual(steps);
  });

  it('hands back control often, also with few large faces (NF-05)', () => {
    // Twelve triangles each, and 160,000 lines through a pair of them.
    const work = comeApart([unit('floor', [[[0, 0, 0], [200, 200, 2]]]), unit('lid', [[[0, 0, 2.1], [200, 200, 4]]])]);
    let times = 0;
    while (!work.next().done) times += 1;
    expect(times).toBeGreaterThan(40);
  });

  it('hands over what it worked out in slices, and stops when nobody waits any more', async () => {
    const units = [unit('battery', [[[-37, -17, 2], [37, 17, 38]]]), unit('tub', tub(40, 20, 40))];
    expect(await comeApartInSlices(units, () => false)).toEqual(run(units));
    expect(await comeApartInSlices(units, () => true)).toBeNull();
  });
});
