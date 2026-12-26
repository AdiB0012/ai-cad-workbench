import { Matrix4, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { boxMesh } from '../core/mock-mesh';
import { Cover } from './cover';
import { inTheWay, type Look, type StandingBody } from './hiding';
import { parseMesh, type ParsedMesh } from './mesh';

/** A box of `size` with its lowest corner at `low`, moved by `by`. */
function box(key: string, low: number[], size: number[], by: [number, number, number] = [0, 0, 0]): StandingBody {
  const [x, y, z] = low as [number, number, number];
  const [l, w, h] = size as [number, number, number];
  return { key, mesh: parseMesh(boxMesh([x, y, z], [x + l, y + w, z + h])), matrix: new Matrix4().makeTranslation(...by) };
}

/** A look from `eye`, with nothing cut away unless `cut` says so. */
function from(eye: [number, number, number], cut: Look['cut'] = () => false): Look {
  const covers = new Map<ParsedMesh, Cover>();
  const coverOf = (mesh: ParsedMesh) => covers.get(mesh) ?? covers.set(mesh, new Cover(mesh)).get(mesh)!;
  return { eye: new Vector3(...eye), reach: 0.999, cut, coverOf };
}

/** From above, in front and to the right, as a project opens. */
const CORNER: [number, number, number] = [150, -150, 150];

/** The link and the plate of the ticket: both start at the project's origin. */
const link = box('link', [-39.5, -4.5, 0], [79, 9, 4]);
const plate = box('plate', [-40, -20, 0], [80, 40, 5]);

describe('inTheWay', () => {
  it('finds the older part that a new one lies in, from every side', () => {
    const inside = box('link', [-39.5, -4.5, 0.5], [79, 9, 4]);
    for (const eye of [CORNER, [0, 0, 300], [0, 0, -300], [-200, 90, 20]] as [number, number, number][]) {
      expect(inTheWay([inside], [plate], from(eye)), eye.join()).toEqual(['plate']);
      expect(inTheWay([plate], [inside], from(eye)), eye.join()).toEqual([]);
    }
    expect(inTheWay([link], [plate], from(CORNER))).toEqual(['plate']);
  });

  it('finds every part that hides some of it, and none that stands clear', () => {
    const lid = box('lid', [-45, -30, 6], [60, 60, 3]);
    const far = box('far', [400, 400, 0], [50, 50, 50]);
    const behind = box('behind', [-40, -20, -30], [80, 40, 10]);
    expect(inTheWay([link], [behind, far, plate, lid], from(CORNER)).sort()).toEqual(['lid', 'plate']);
  });

  it('finds nothing in the way of a part in plain sight, or of no part', () => {
    const peg = box('peg', [-5, -5, 0], [10, 10, 60]);
    // The plate hides the peg's foot alone.
    expect(inTheWay([peg], [plate], from(CORNER))).toEqual([]);
    expect(inTheWay([link], [], from(CORNER))).toEqual([]);
    expect(inTheWay([], [plate], from(CORNER))).toEqual([]);
  });

  it('counts what hides a quarter of the part as little, and more than that as too much', () => {
    // Seen from straight above and far away, the lid hides its share of the top.
    const table = box('table', [0, 0, 0], [100, 100, 1]);
    const lid = (share: number) => box('lid', [0, 0, 5], [100 * share, 100, 1]);
    const above = from([50, 50, 3000]);
    expect(inTheWay([table], [lid(0.22)], above)).toEqual([]);
    expect(inTheWay([table], [lid(0.28)], above)).toEqual(['lid']);
    // Two that each hide little hide too much together.
    const other = box('other', [80, 0, 5], [20, 100, 1]);
    expect(inTheWay([table], [lid(0.15)], above)).toEqual([]);
    expect(inTheWay([table], [other], above)).toEqual([]);
    expect(inTheWay([table], [lid(0.15), other], above).sort()).toEqual(['lid', 'other']);
  });

  it('counts what is large in the picture, not what is large in millimetres', () => {
    // The lid lies over the half that is close to the eye.
    const road = box('road', [0, 0, 0], [1000, 20, 1]);
    const lid = box('lid', [0, 0, 5], [130, 20, 1]);
    expect(inTheWay([road], [lid], from([60, 10, 100]))).toEqual(['lid']);
    expect(inTheWay([road], [lid], from([500, 10, 4000]))).toEqual([]);
  });

  it('does not count what the part hides itself', () => {
    // The low half lies under the high one, and the wall behind hides neither.
    const step = [box('low', [0, 0, 0], [50, 50, 10]), box('high', [0, 0, 30], [50, 50, 10])];
    const wall = box('wall', [-10, 0, 12], [60, 50, 10]);
    expect(inTheWay(step, [wall], from([25, 25, 500]))).toEqual([]);
    expect(inTheWay([step[0]!], [wall], from([25, 25, 500]))).toEqual(['wall']);
  });

  it('leaves alone what only shares a face with the part, where the ghost shows on top', () => {
    // From below, both lie on the ground.
    expect(inTheWay([link], [plate], from([0, 0, -300]))).toEqual([]);
    const longer = box('plate', [-40, -20, 0], [120, 40, 5]);
    expect(inTheWay([longer], [plate], from(CORNER))).toEqual([]);
  });

  it('looks at the bodies where they stand', () => {
    const away = { ...plate, matrix: new Matrix4().makeTranslation(300, 0, 0) };
    expect(inTheWay([link], [away], from(CORNER))).toEqual([]);
    const turn = new Matrix4().makeRotationZ(Math.PI / 2).setPosition(300, 0, 0);
    expect(inTheWay([{ ...link, matrix: turn }], [{ ...plate, matrix: turn }], from(CORNER))).toEqual(['plate']);
  });

  it('counts neither what a section cuts away of the part nor what it cuts off in front of it', () => {
    // Everything above the middle of the link is gone.
    expect(inTheWay([link], [plate], from([0, 0, 300], ({ z }) => z > 4.5))).toEqual([]);
    expect(inTheWay([link], [plate], from([0, 0, 300], ({ z }) => z > 4.9))).toEqual([]);
    expect(inTheWay([link], [plate], from([0, 0, 300], ({ z }) => z > 5.1))).toEqual(['plate']);
    // Nothing of the link is left.
    expect(inTheWay([link], [plate], from(CORNER, () => true))).toEqual([]);
  });

  it('holds a body without a triangle', () => {
    const none: ParsedMesh = { ...plate.mesh, triangles: new Uint32Array(0), positions: new Float32Array(0) };
    expect(inTheWay([{ ...plate, mesh: none }], [plate], from(CORNER))).toEqual([]);
    expect(inTheWay([{ ...plate, mesh: none }, link], [plate, { ...plate, key: 'none', mesh: none }], from(CORNER))).toEqual(['plate']);
  });
});
