import { describe, expect, it } from 'vitest';
import { Mesh, Vector3 } from 'three';
import type { Sheet } from '../core';
import { BlueprintLayer, facingOf, meets, placeOf, shrink, type SheetDrawing, type SheetImage } from './blueprints';

/** 1:7 of a car's side view, whose front axle is the model's origin (F-103). */
const MM_PER_PX = 3600 / 7 / 500;
const SIDE: Sheet = { corner_mm: [-200 * MM_PER_PX, 40, 220 * MM_PER_PX], right: [1, 0, 0], down: [0, 0, -1], mm_per_px: MM_PER_PX };
const side = (more: Partial<SheetDrawing> = {}): SheetDrawing => ({ id: 'side_view', file: 'a.png', sheet: SIDE, size_px: [900, 300], opacity_pct: 60, points: null, ...more });
const PICTURE = { width: 900, height: 300 } as SheetImage;
const IMAGES = new Map([['a.png', PICTURE]]);

const meshes = (layer: BlueprintLayer) => layer.group.children.filter((child): child is Mesh => child instanceof Mesh);

describe('a blueprint in the viewport (F-700)', () => {
  it('has each of its pixels where the core laid it', () => {
    expect(placeOf(SIDE, [200, 220]).distanceTo(new Vector3(0, 40, 0))).toBeLessThan(1e-9);
    expect(placeOf(SIDE, [700, 220]).distanceTo(new Vector3(3600 / 7, 40, 0))).toBeLessThan(1e-9);
    expect(facingOf(SIDE).toArray()).toEqual([0, -1, 0]);
  });

  it('says where a click meets it, from both sides and not past its edges', () => {
    const [front, back] = [new Vector3(0, -500, 0), new Vector3(0, 500, 0)];
    const met = meets(side(), front, new Vector3(0, 1, 0))!;
    expect(met.px[0]).toBeCloseTo(200);
    expect(met.px[1]).toBeCloseTo(220);
    expect(met.distance).toBeCloseTo(540);
    expect(meets(side(), back, new Vector3(0, -1, 0))!.px[0]).toBeCloseTo(200);
    // Behind the viewer, along the sheet, and beside it.
    expect(meets(side(), front, new Vector3(0, -1, 0))).toBeNull();
    expect(meets(side(), front, new Vector3(1, 0, 0))).toBeNull();
    expect(meets(side(), new Vector3(-300, -500, 0), new Vector3(0, 1, 0))).toBeNull();
  });

  it('is drawn at its size, as see-through as the user wants, once its picture is there', () => {
    const layer = new BlueprintLayer();
    layer.set([side()], new Map());
    expect([layer.shown, meshes(layer)]).toEqual([[], []]);
    layer.set([side()], IMAGES);
    const [mesh] = meshes(layer);
    expect(mesh!.material).toMatchObject({ opacity: 0.6, transparent: true, depthWrite: false });
    const size = layer.box.getSize(new Vector3());
    expect(size.x).toBeCloseTo(900 * MM_PER_PX);
    expect([size.y, layer.box.min.y]).toEqual([0, 40]);
    // The first row of the picture is the top of the sheet.
    const corners = mesh!.geometry.getAttribute('position');
    const uv = mesh!.geometry.getAttribute('uv');
    const top = [0, 1, 2, 3].filter((i) => uv.getY(i) === 0).map((i) => corners.getZ(i));
    expect(top.every((z) => z > 0)).toBe(true);
    layer.dispose();
    expect(layer.group.children).toHaveLength(0);
  });

  it('keeps one picture for the blueprints of one image, and the nearest is the one a click meets', () => {
    const layer = new BlueprintLayer();
    const near = side({ id: 'near', sheet: { ...SIDE, corner_mm: [SIDE.corner_mm[0], -20, SIDE.corner_mm[2]] } });
    layer.set([side(), near], IMAGES);
    const maps = meshes(layer).map((mesh) => (mesh.material as unknown as { map: unknown }).map);
    expect(maps[0]).toBe(maps[1]);
    expect(layer.meet(new Vector3(0, -500, 0), new Vector3(0, 1, 0))?.id).toBe('near');
    expect(layer.meet(new Vector3(0, 500, 0), new Vector3(0, -1, 0))?.id).toBe('side_view');
  });

  it('draws the line between the two points of an open form', () => {
    const layer = new BlueprintLayer();
    layer.set([side({ points: [[200, 220], null] })], IMAGES);
    const plain = layer.group.children.length;
    layer.set([side({ points: [[200, 220], [700, 220]] })], IMAGES);
    expect(layer.group.children.length).toBeGreaterThan(plain);
  });

  it('makes a picture smaller that a graphics card would not take', () => {
    expect(shrink([900, 300], 8192)).toBe(1);
    expect(shrink([16_384, 1000], 8192)).toBe(0.5);
    const share = shrink([10_000, 10_000], 16_384);
    expect((10_000 * share) ** 2).toBeCloseTo(32e6, -2);
  });
});
