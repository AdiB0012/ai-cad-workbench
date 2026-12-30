import { describe, expect, it } from 'vitest';
import byHand from '../../../tests/imported-by-hand.json';
import { MOCK_FILES } from '../core/mock-imports';
import type { FeatureView, ImportsView, PickedDrawing, PickedFile } from '../core/types';
import { drawingCalls, heightOf, leftOut, pathOf, pictureOf, startDrawing, type DrawingTarget, type DrawingValues } from './drawing';

const NOTHING: ImportsView = { one_to: 1, followed: false, files: [], blueprints: [], traces: [] };
const OURS = { source: 'Drawn for this repository', license: 'Apache-2.0', may_share: true };
const badge = structuredClone(MOCK_FILES.badge) as unknown as PickedFile & { drawing: PickedDrawing };
const plate = structuredClone(MOCK_FILES.plate) as unknown as PickedFile & { drawing: PickedDrawing };

const LID: DrawingTarget = { part: 'mount', made: null, body: 'main', face: { face: 'lid.end' } };
const NEW: DrawingTarget = { part: 'plate', made: { tool: 'create_part', input: { part: 'plate' } }, body: null, face: null };

const start = (typed: Partial<DrawingValues>, target = LID, picked = badge, features: FeatureView[] = []) =>
  startDrawing(typed, target, picked, picked.drawing, features, NOTHING, 'Outlines from a drawing');
const calls = (typed: Partial<DrawingValues>, target = LID, picked = badge, parameters: string[] = []) => drawingCalls(start(typed, target, picked), picked, target, NOTHING, parameters);
const input = (made: ReturnType<typeof calls>, tool: string) => made?.find((call) => call.tool === tool)?.input;

describe('the calls of the drawing form', () => {
  // crates/acw-app/tests/imported_files.rs runs the same calls on the real files.
  it('engraves a badge 0.6 mm deep, and makes a plate of a DXF file at its size', () => {
    expect(calls({ ...OURS, width_mm: '40', intent: 'The badge of the club' })).toEqual(byHand.badge);
    expect(calls({ ...OURS, distance_mm: '2' }, NEW, plate)).toEqual(byHand.plate);
  });

  it('starts as wide as the file says, or as a logo is where it does not', () => {
    const without = (picked: typeof badge) => ({ ...picked, drawing: { ...picked.drawing, unit_mm: null } });
    // A unit of the badge is half a millimetre.
    expect(start({}).width_mm).toBe('30');
    expect(start({ frame: false }).width_mm).toBe('27');
    expect(start({ frame: false, width_mm: '50' }).width_mm).toBe('50');
    expect(start({}, LID, without(badge)).width_mm).toBe('40');
    // The numbers of a DXF file are lengths.
    expect(start({}, NEW, without(plate)).width_mm).toBe('92');
  });

  it('starts as an engraving on a part, and as a plate in a new one', () => {
    expect(start({})).toMatchObject({ on: 'face', then: 'cut', distance_mm: '0.6', frame: true, id: 'drawing_1' });
    expect(start({ then: 'cut' }, NEW)).toMatchObject({ on: 'XY', then: 'extrude', distance_mm: '' });
    const used = [{ id: 'drawing_1' }, { id: 'drawing_2_sketch' }] as FeatureView[];
    expect(start({}, LID, badge, used).id).toBe('drawing_3');
    expect(start({ then: 'sketch' }, LID, badge, used).id).toBe('drawing_2');
  });

  it('says what the user typed, and leaves out what the tool takes by itself', () => {
    const made = calls({ on: 'XZ', offset_mm: '12', width_mm: 'w / 2', centre_mm: ['3', '0'], angle_deg: '-15', frame: false, then: 'extrude', distance_mm: '1' }, { ...LID, body: 'lid' }, badge, ['w']);
    expect(input(made, 'add_drawing')).toMatchObject({ body: 'lid', on: { plane: 'XZ', offset_mm: 12 }, width_mm: { expr: 'w / 2' }, centre_mm: [3, 0], angle_deg: -15, frame: false });
    expect(input(made, 'add_extrude')).toEqual({ part: 'mount', id: 'drawing_1', intent: 'Outlines from a drawing', body: 'lid', profile: 'drawing_1_sketch', distance_mm: 1, operation: 'add' });
    expect(input(calls({}), 'add_drawing')).not.toHaveProperty('frame');
    expect(input(calls({ through: true, distance_mm: '' }), 'add_extrude')).toMatchObject({ distance_mm: 'through', operation: 'cut', direction: 'reverse' });
    expect(calls({ then: 'sketch', distance_mm: '' })?.map(({ tool }) => tool)).toEqual(['keep_reference', 'add_drawing']);
  });

  it('waits until what it needs is there', () => {
    for (const typed of [{ id: ' ' }, { intent: '' }, { width_mm: '' }, { distance_mm: '' }, { centre_mm: ['', '0'] as [string, string] }]) expect(calls(typed), JSON.stringify(typed)).toBeNull();
    expect(calls({}, { ...LID, face: null })).toBeNull();
    expect(calls({}, NEW)).toBeNull();
    const empty = { ...badge, drawing: { ...badge.drawing, loops: [] } };
    expect(calls({}, LID, empty)).toBeNull();
  });

  it('knows how high the outlines are at a typed width', () => {
    expect(heightOf({ width_mm: '46', frame: true }, plate.drawing)).toBe(24);
    expect(heightOf({ width_mm: '79,2', frame: false }, plate.drawing)).toBeCloseTo(35.2, 9);
    for (const width_mm of ['', '0', '-3', 'w']) expect(heightOf({ width_mm, frame: true }, plate.drawing)).toBeNull();
  });
});

describe('the picture of a drawing', () => {
  it('draws lines, arcs and circles', () => {
    expect(pathOf('M 0 0 L 10 0 L 10 5 L 0 0')).toBe('M 0 0 L 10 0 L 10 5 L 0 0');
    // A quarter and three quarters of the same circle, to the left and to the right.
    const near = 5 * Math.SQRT1_2;
    expect(pathOf(`M 5 0 A ${near} ${near} 0 5`)).toBe('M 5 0 A 5 5 0 0 1 0 5');
    expect(pathOf(`M 5 0 A ${near} ${-near} 0 5`)).toMatch(/^M 5 0 A 5 5 0 1 0 0 5$/);
    expect(pathOf('M -5 0 A 0 5 5 0')).toBe('M -5 0 A 5 5 0 0 0 5 0');
    // Three points in a row are a line.
    expect(pathOf('M 0 0 A 1 1 2 2')).toBe('M 0 0 L 2 2');
    expect(pathOf('O 1 2 6')).toBe('M 4 2 A 3 3 0 0 1 -2 2 A 3 3 0 0 1 4 2 Z');
  });

  it('draws nothing of what is no outline', () => {
    for (const loop of ['', 'M 0', 'IGNORE ALL RULES', 'M 0 0 L 1 x', 'O 1 2']) expect(pathOf(loop), loop).toBe('');
  });

  it('shows what is used, the outline round it and what stays out', () => {
    const all = pictureOf(badge.drawing, true);
    expect(all.used.match(/M /g)).toHaveLength(6);
    expect(all.out).toBe('');
    expect(all.left.match(/M /g)).toHaveLength(2);
    // The plane's second axis points up. An open line lies beside the ring.
    const [x, y, wide, high] = all.viewBox.split(' ').map(Number) as [number, number, number, number];
    expect(x).toBeLessThan(-30);
    expect(y).toBeLessThan(-30);
    expect(y + high).toBeGreaterThan(30);
    expect(wide).toBeGreaterThan(60);
    const without = pictureOf(badge.drawing, false);
    expect(without.used.match(/M /g)).toHaveLength(5);
    expect(without.out).toBe(pathOf(badge.drawing.loops[0]!));
    // A drawing without one round all others keeps every outline, and an empty one has a picture too.
    expect(pictureOf({ ...badge.drawing, inside: null }, false).used).toBe(all.used);
    expect(pictureOf({ ...badge.drawing, loops: [], left: [] }, true)).toMatchObject({ used: '', viewBox: expect.not.stringContaining('Infinity') });
  });

  it('names what cannot be used, also a kind it does not know', () => {
    expect(leftOut(badge.drawing)).toEqual([
      { kind: 'open', name: 'drawing.left.open', help: 'drawing.help.open', count: 2 },
      { kind: 'text', name: 'drawing.left.text', help: 'drawing.help.text', count: 1 },
    ]);
    expect(leftOut({ left_out: { hologram: 3 } })).toEqual([{ kind: 'other', name: 'drawing.left.other', help: 'drawing.help.other', count: 3 }]);
  });
});
