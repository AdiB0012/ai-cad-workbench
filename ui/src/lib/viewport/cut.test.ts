import { Box3, BufferAttribute, BufferGeometry, Matrix4, Mesh, Plane, PlaneGeometry, Vector3 } from 'three';
import { LineSegments2 } from 'three/addons/lines/LineSegments2.js';
import { describe, expect, it } from 'vitest';
import { Cover } from './cover';
import { BOUGHT_KINDS, boughtPaint, type CutBody, CutLayer, type CutPaint, PART_COLORS, partPaint, spanOf } from './cut';
import { faceNamed, type LidBody, lidBody } from './fixtures/screwed-lid';
import type { Section } from './section';

function cutBody(body: LidBody, paint: CutPaint, more: Partial<CutBody> = {}): CutBody {
  const geometry = new BufferGeometry();
  geometry.setAttribute('position', new BufferAttribute(body.mesh.positions, 3));
  geometry.setIndex(new BufferAttribute(body.mesh.triangles, 1));
  const cover = new Cover(body.mesh);
  return { key: `${body.part}.${body.body}`, mesh: body.mesh, geometry, matrix: new Matrix4(), cover: () => cover, paint, opacity: 1, ghost: false, ...more };
}

const [base, lid, insert, screw] = [lidBody('base', 'main'), lidBody('lid', 'main'), lidBody('base', 'insert'), lidBody('lid', 'screw')];
/** In the order the view lists them: parts, inserts, screws. */
const bodies = () => [cutBody(base, partPaint(0)), cutBody(lid, partPaint(1)), cutBody(insert, boughtPaint('heat_insert')), cutBody(screw, boughtPaint('screw'))];
const box = new Box3(new Vector3(-15, -10, 0), new Vector3(15, 10, 16));
/** Through the middle of the screw, seen from the front. */
const middle: Section = { way: [0, 1, 0], at: 0, hidden: 'before' };

function layer(section: Section | null = middle, list = bodies()): CutLayer {
  const made = new CutLayer(new Plane());
  made.set(section, list, box);
  return made;
}
const at = (cut: CutLayer, x: number, z: number) => cut.bodyAt(new Vector3(x, 0, z));
const fills = (cut: CutLayer) => cut.group.children.filter((o): o is Mesh => o instanceof Mesh && o.geometry instanceof PlaneGeometry && o.visible);

describe('the cut (F-109)', () => {
  it('shows the wall, the insert, the screw and the air below it as four things', () => {
    const cut = layer();
    expect(cut.cutting).toEqual(['base.main', 'lid.main', 'base.insert', 'lid.screw']);
    expect(at(cut, 8, 5)).toBe('base.main');
    expect(at(cut, 1.9, 8)).toBe('base.insert');
    expect(at(cut, 0, 8)).toBe('lid.screw');
    // The insert ends at 4.3 mm and the screw at 5 mm; the hole goes down to 2 mm.
    expect(at(cut, 0, 3)).toBeNull();
    expect(at(cut, 0, 1)).toBe('base.main');
    expect(at(cut, 8, 11.5)).toBe('lid.main');
    // The gap around the screw in the lid's hole.
    expect(at(cut, 1.6, 11.5)).toBeNull();
  });

  it('fills only what the plane goes through, each body after the one before', () => {
    const cut = layer({ way: [0, 0, 1], at: 3, hidden: 'past' });
    expect(cut.cutting).toEqual(['base.main']);
    expect(fills(cut)).toHaveLength(1);
    const all = fills(layer());
    expect(all).toHaveLength(4);
    const orders = all.map((fill) => fill.renderOrder);
    expect([...orders].sort((a, b) => a - b)).toEqual(orders);
    expect(new Set(orders).size).toBe(4);
    expect(layer(null).cutting).toEqual([]);
  });

  it('draws the lines of a surface that does not close, and fills nothing (F-704)', () => {
    const cut = layer(middle, [cutBody(base, partPaint(0)), cutBody(screw, { ...boughtPaint('component'), open: true })]);
    expect(cut.cutting).toEqual(['base.main', 'lid.screw']);
    expect(fills(cut)).toHaveLength(1);
    expect(cut.group.children.filter((o) => o instanceof LineSegments2)).toHaveLength(2);
    // Nobody can tell its inside, so a click there goes on to what lies behind.
    expect(at(cut, 0, 8)).toBeNull();
  });

  it('moves with the plane, and cuts again only when it moves', () => {
    const list = bodies();
    const cut = layer(middle, list);
    const outlines = () => cut.group.children.filter((o) => o instanceof LineSegments2);
    const before = outlines();
    expect(before).toHaveLength(4);
    cut.set(middle, list, box);
    expect(outlines().every((line) => before.includes(line))).toBe(true);
    cut.set({ ...middle, at: 1 }, list, box);
    expect(outlines()).toHaveLength(4);
    expect(outlines().some((line) => before.includes(line))).toBe(false);
    // A body rebuilt with another mesh is cut anew too.
    const moved = outlines();
    cut.set({ ...middle, at: 1 }, [cutBody(base, partPaint(0)), ...list.slice(1)], box);
    expect(outlines().filter((line) => moved.includes(line))).toHaveLength(3);
    cut.set(null, [], box);
    expect(outlines()).toEqual([]);
    expect(cut.around).toBeNull();
  });

  it('cuts a part where it stands, turned and moved', () => {
    // On its side, 50 mm along X: the block's Z runs along -Y.
    const matrix = new Matrix4().makeRotationX(Math.PI / 2).setPosition(50, 0, 0);
    const cut = layer({ way: [0, 1, 0], at: -5, hidden: 'before' }, [cutBody(base, partPaint(0), { matrix })]);
    const hit = (x: number, z: number) => cut.bodyAt(new Vector3(x, -5, z));
    // Cut across the hole, 5 mm up the block.
    expect([hit(50, 0), hit(50, 5), hit(64, 9), hit(0, 5)]).toEqual([null, 'base.main', 'base.main', null]);
    const ends: number[] = [];
    cut.lines((_, __, from, to) => ends.push(from.y, to.y));
    expect(ends.length).toBeGreaterThan(8);
    for (const y of ends) expect(y).toBeCloseTo(-5, 2);
    const line = cut.lineOn('base.main', faceNamed(base, 'seat[a].wall'), [53, -5, 0])!;
    expect(line.at[0]).toBeCloseTo(52.186, 2);
    // In the block's own coordinates it lies 5 mm up.
    expect(line.points[2]).toBeCloseTo(5, 2);
  });

  it('looks through a waiting change: it lies over the part it changes, and is no part of the model', () => {
    const cut = layer(middle, [cutBody(base, partPaint(0)), cutBody(base, partPaint(0), { key: 'ghost|base.main', ghost: true, opacity: 0.35 }), cutBody(lid, partPaint(1), { ghost: true, opacity: 0.35 })]);
    expect(cut.cutting).toEqual(['base.main']);
    expect([at(cut, 8, 5), at(cut, 8, 11.5)]).toEqual(['base.main', null]);
    expect(cut.bodyAt(new Vector3(8, 0, 5), (key) => key === 'base.main')).toBeNull();
    const keys = new Set<string>();
    cut.lines((key) => keys.add(key));
    expect([...keys]).toEqual(['base.main']);
    expect(cut.lineOn('lid.main', 0, [0, 0, 11])).toBeNull();
  });

  it('frames all the plane may go through', () => {
    const around = layer().around!;
    expect(around).toHaveLength(4);
    const reach = (i: number) => [Math.min(...around.map((c) => c[i]!)), Math.max(...around.map((c) => c[i]!))];
    expect(reach(0)[0]).toBeLessThan(-15);
    expect(reach(0)[1]).toBeGreaterThan(15);
    expect(reach(2)[0]).toBeLessThan(0);
    expect(reach(2)[1]).toBeGreaterThan(16);
    for (const corner of around) expect(corner[1]).toBeCloseTo(0, 2);
  });

  it('gives neighbours in the project other colours and other lines, and each bought kind its own colour', () => {
    const paints = Array.from({ length: 24 }, (_, i) => partPaint(i));
    for (let i = 1; i < paints.length; i += 1) {
      expect(paints[i]!.color).not.toBe(paints[i - 1]!.color);
      expect(paints[i]!.hatch).not.toBe(paints[i - 1]!.hatch);
    }
    expect(new Set(paints.map(({ color, hatch }) => `${color} ${hatch}`)).size).toBe(24);
    expect(partPaint(PART_COLORS).color).toBe(0);
    expect(new Set(BOUGHT_KINDS.map((kind) => boughtPaint(kind).color)).size).toBe(BOUGHT_KINDS.length);
  });

  it('measures a box along any way', () => {
    expect(spanOf(box, [0, 0, 1])).toEqual([0, 16]);
    expect(spanOf(box, [0, -1, 0])).toEqual([-10, 10]);
    const [low, high] = spanOf(box, [0.6, 0, 0.8]);
    expect([low, high].map((v) => Number(v.toFixed(6)))).toEqual([-9, 21.8]);
  });
});
