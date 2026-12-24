// The steps of the overhang map, and which body gets which of its materials (F-600).
import { Plane, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { MAP_COLORS, mapColorAt, mapSteps, OverhangMap, printWay } from './overhang';

const UP = { up: [0, 0, 1] as [number, number, number], height: 0 };
const ON_SIDE = { up: [1, 0, 0] as [number, number, number], height: 20 };

describe('the steps of the map', () => {
  it('run from a wall to a ceiling with the limit in the middle', () => {
    expect(mapSteps(45)).toEqual([0, 15, 30, 45, 60, 75, 90]);
    expect(mapSteps(60)).toEqual([0, 20, 40, 60, 70, 80, 90]);
    expect(mapSteps(45)).toHaveLength(MAP_COLORS);
  });

  it('give each angle one colour, and the limit itself still one that prints', () => {
    // What faces up or stands straight does not lean out.
    expect([-90, -10, 0, 0.04].map((angle) => mapColorAt(angle, 45))).toEqual([0, 0, 0, 0]);
    expect([1, 15, 16, 30, 31, 45].map((angle) => mapColorAt(angle, 45))).toEqual([1, 1, 2, 2, 3, 3]);
    expect([45.04, 45.1, 60, 61, 75, 76, 90].map((angle) => mapColorAt(angle, 45))).toEqual([3, 4, 4, 5, 5, 6, 6]);
  });

  it('are counted from the side the part prints on', () => {
    // Turned so that its X points up, 20 mm over the plate.
    const pose = { rotation: [[0, 0, -1], [0, 1, 0], [1, 0, 0]] as [[number, number, number], [number, number, number], [number, number, number]], move_mm: [5, 6, 20] as [number, number, number] };
    expect(printWay(pose)).toEqual(ON_SIDE);
  });
});

describe('the materials of the map', () => {
  it('are one for each way to print, and none for a body nobody knows how it prints', () => {
    const map = new OverhangMap();
    expect(map.material('a', false)).toBeNull();
    map.set(45, new Map([['a', UP], ['b', UP], ['c', ON_SIDE], ['d', null]]));
    expect(map.shown).toBe(true);
    const a = map.material('a', false);
    expect(map.material('b', false)).toBe(a);
    expect(map.material('c', false)).not.toBe(a);
    expect(map.material('a', true)).not.toBe(a);
    expect(map.material('d', false)).toBeNull();
    expect(map.material('e', false)).toBeNull();
    expect(map.size).toBe(3);
    // What is not needed any more goes, and with the map all of it.
    map.set(45, new Map([['a', UP]]));
    expect(map.size).toBe(2);
    expect(map.material('a', false)).toBe(a);
    map.set(0, null);
    expect([map.size, map.shown, map.material('a', false)]).toEqual([0, false, null]);
  });

  it('follow the limit, the colours, the cut and the see-through view', () => {
    const map = new OverhangMap();
    map.setColors(Array.from({ length: MAP_COLORS }, (_, i) => `#0000${i}0`));
    map.set(45, new Map([['a', UP]]));
    const material = map.material('a', false)!;
    expect(material.uniforms.uSteps!.value).toEqual([0, 15, 30, 45, 60, 75]);
    expect(material.uniforms.uColors!.value).toHaveLength(MAP_COLORS);
    map.set(60, new Map([['a', UP]]));
    expect(material.uniforms.uSteps!.value).toEqual([0, 20, 40, 60, 70, 80]);
    const cut = [new Plane(new Vector3(1, 0, 0), 0)];
    map.setLook(cut, () => ({ transparent: true, opacity: 0.4, depthWrite: false }));
    expect(material).toMatchObject({ transparent: true, depthWrite: false, clippingPlanes: cut });
    expect(material.uniforms.uOpacity!.value).toBe(0.4);
  });
});
