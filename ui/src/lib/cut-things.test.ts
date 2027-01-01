import { afterEach, describe, expect, it } from 'vitest';
import type { Bought, PartMesh, PartView, ReferenceFile } from './core/types';
import { cutThing, thingsOf } from './cut-things';
import { setLocale } from './i18n/index.svelte';
import { boughtPaint, partPaint } from './viewport/cut';
import type { Stand } from './viewport/stands';

const placed = (id: string, kind: string, inputs = {}) => ({ id, kind, name: `Name of ${id}`, inputs });
const parts = [
  { id: 'base', features: [placed('insert', 'standard_part')] },
  { id: 'lid', features: [placed('screw', 'standard_part'), placed('clip', 'component')] },
  { id: 'motor', features: [placed('can', 'import', { file: 'aa.step' }), placed('scan', 'import', { file: 'bb.stl' }), placed('lost', 'import', { file: 'cc.stl' })] },
] as unknown as PartView[];
const files = [{ file: 'aa.step', name: 'Motor 28.step' }, { file: 'bb.stl', name: 'scan.stl' }] as ReferenceFile[];
const body = (id: string, standard: boolean, open?: true) => ({ body: id, handle: `h-${id}`, standard_part: standard, faces: [], edges: [], triangles: 1, ...(open && { open }) });
const meshes = [
  { part: 'base', state: 'ready', bodies: [body('main', false), body('insert', true)], error: null },
  { part: 'lid', state: 'ready', bodies: [body('main', false), body('screw', true), body('clip', true)], error: null },
  { part: 'motor', state: 'ready', bodies: [body('can', true), body('scan', true, true), body('lost', true)], error: null },
] as unknown as PartMesh[];
const item = (kind: 'heat_insert' | 'screw', size: string) => ({ kind, size, style: null, length_mm: null, component: null });
const bought = [
  { item: item('heat_insert', 'M3x5.7'), count: 4, at: [{ part: 'base', feature: 'insert', count: 4 }] },
  { item: item('screw', 'M3'), count: 4, at: [{ part: 'lid', feature: 'screw', count: 4 }] },
] as Bought[];
const stand = (part: string, id: string, place: string | null = null): Stand => ({ key: `${place}.${id}`, handle: `h-${id}`, part, place, pose: null, faces: [], standard: id !== 'main' });
const thing = (one: Stand) => cutThing(one, parts, meshes, bought, files);

afterEach(() => setLocale('en'));

describe('what the cut goes through (F-109)', () => {
  it('names a part, in the colour of its number in the project', () => {
    expect(thing(stand('lid', 'main'))).toEqual({ id: 'part.lid', name: 'Lid', paint: partPaint(1), target: { part: { part: 'lid' } } });
  });

  it('gives a part the user buys the colour of a component (F-404)', () => {
    const rod = cutThing(stand('lid', 'main'), [parts[0]!, { ...parts[1]!, not_printed: true }], meshes, bought, files);
    expect(rod).toEqual({ id: 'part.lid', name: 'Lid', paint: boughtPaint('component'), target: { part: { part: 'lid' } } });
  });

  it('leaves the colours to the overhang map, but keeps the lines and what is bought', () => {
    const plain = (one: Stand) => cutThing(one, parts, meshes, bought, files, true).paint;
    expect(plain(stand('lid', 'main'))).toEqual({ color: 'plain', hatch: partPaint(1).hatch });
    expect(plain(stand('lid', 'screw'))).toEqual(boughtPaint('screw'));
  });

  it('names a bought part by what it is, in the colour of its kind, and selects the feature that places it', () => {
    const insert = thing(stand('base', 'insert'));
    expect(insert.name).toBe('M3 × 5.7 heat insert');
    expect(insert.paint).toEqual(boughtPaint('heat_insert'));
    expect(insert.target).toEqual({ features: [{ part: 'base', feature: 'insert' }] });
    // One the list of bought parts does not have, as before a rebuild is through.
    expect(thing(stand('lid', 'clip'))).toMatchObject({ paint: boughtPaint('component'), target: { features: [{ part: 'lid', feature: 'clip' }] } });
  });

  it('names a file the user brought in as they know it, and has no inside for a surface that does not close (F-700)', () => {
    const target = (feature: string) => ({ features: [{ part: 'motor', feature }] });
    expect(thing(stand('motor', 'can'))).toEqual({ id: 'import.aa.step', name: 'Motor 28.step', paint: boughtPaint('component'), target: target('can') });
    expect(thing(stand('motor', 'scan'))).toEqual({ id: 'import.bb.stl', name: 'scan.stl', paint: { ...boughtPaint('component'), open: true }, target: target('scan') });
    // One whose file the project does not list goes by the feature.
    expect(thing(stand('motor', 'lost'))).toMatchObject({ id: 'import.motor.lost', name: 'Name of lost' });
  });

  it('lists each thing once, wherever it stands', () => {
    const stands = [stand('lid', 'main', 'left'), stand('lid', 'main', 'right'), stand('base', 'insert', 'a'), stand('lid', 'screw', 'left'), stand('lid', 'screw', 'right')];
    expect(thingsOf(stands, thing).map(({ paint }) => paint.color)).toEqual([1, 'heat_insert', 'screw']);
  });
});
