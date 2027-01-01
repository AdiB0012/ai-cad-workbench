import { describe, expect, it } from 'vitest';
import type { OnPlate, PartMesh, PieceView, PlaceChange, PlaceView, Pose } from '../core';
import type { LoadedBody } from './loader';
import { analyzeGhost, analyzeStands, ghostOf, hiddenKeys, piecesOf, pieceStands, plateGhost, plateStands, replacedBy, sceneBodies, standsOf } from './stands';

const at = (x: number): Pose => ({ rotation: [[1, 0, 0], [0, 1, 0], [0, 0, 1]], move_mm: [x, 0, 0] });

function mesh(part: string, handle: string): PartMesh {
  return { part, state: 'ready', error: null, bodies: [{ body: 'main', standard_part: false, handle, triangles: 12, faces: [['top']], edges: [] }] };
}

function place(name: string, part: string, pose: Pose | null): PlaceView {
  return { place: name, part, input: {}, pose, waits: false, error: null, intent: null };
}

function change(name: string, part: string, what: Partial<PlaceChange>): PlaceChange {
  return { place: name, part, change: 'changed', fields: [], moves: false, before: null, after: null, ...what };
}

const MESHES = [mesh('wheel', 'w'), mesh('nose', 'n'), mesh('wing', 'g')];
const PLACES = [place('wheel_l', 'wheel', at(1)), place('wheel_r', 'wheel', at(2)), place('nose', 'nose', null)];
const keys = (stands: { key: string }[]) => stands.map((s) => s.key);

describe('where the parts stand in the view (F-111)', () => {
  it('is as modeled in every mode but Assemble', () => {
    for (const mode of ['design', 'print'] as const) {
      const stands = standsOf(mode, MESHES, PLACES);
      expect(keys(stands)).toEqual(['w', 'n', 'g']);
      expect(stands.every((s) => s.place === null && s.pose === null)).toBe(true);
    }
  });

  it('is at each place in Assemble mode, and as modeled for a part without one', () => {
    const stands = standsOf('assemble', MESHES, PLACES);
    // The nose has a place the core could not work out: it shows nowhere.
    expect(keys(stands)).toEqual(['wheel_l|w', 'wheel_r|w', 'g']);
    expect(stands.map((s) => s.pose?.move_mm[0])).toEqual([1, 2, undefined]);
  });

  it('hides a part at all its places, and a shared body only with its last part (F-109)', () => {
    expect(hiddenKeys(standsOf('assemble', MESHES, PLACES), new Set(['wheel']))).toEqual(['wheel_l|w', 'wheel_r|w']);
    const twins = standsOf('design', [mesh('a', 'x'), mesh('b', 'x')], []);
    expect(hiddenKeys(twins, new Set(['a']))).toEqual([]);
    expect(hiddenKeys(twins, new Set(['a', 'b']))).toEqual(['x', 'x']);
  });

  it('draws each stand with its part’s mesh, and leaves out one that did not load', () => {
    const body = { part: 'wheel', handle: 'w', mesh: {}, waiting: true, standard: false } as LoadedBody;
    const bodies = sceneBodies(standsOf('assemble', MESHES, PLACES), [body]);
    expect(bodies.map((b) => [b.key, b.waiting, b.pose?.move_mm[0]])).toEqual([['wheel_l|w', true, 1], ['wheel_r|w', true, 2]]);
    // A part the user buys looks like what is bought for the others (F-404).
    const looks = (bought: string[]) => sceneBodies(standsOf('design', MESHES, PLACES), [body], new Set(bought)).map((b) => b.standard);
    expect([looks([]), looks(['wheel'])]).toEqual([[false], [true]]);
  });
});

describe('the pieces on a build plate (F-511)', () => {
  const piece = (part: string, copy: number, pose: Pose | null) => ({ part, copy, pose, at_mm: [0, 0], size_mm: null, turn_deg: 0, supports: false, in_the_way: [] }) as PieceView;

  it('stand where they lie there, each with a key of its own', () => {
    const wheel = mesh('wheel', 'w');
    wheel.bodies.push({ ...wheel.bodies[0]!, body: 'bearing', handle: 'b', standard_part: true });
    const stands = pieceStands([wheel, mesh('nose', 'n')], [piece('wheel', 1, at(3)), piece('wheel', 2, at(70)), piece('nose', 1, null), piece('gone', 1, at(1))]);
    // The bearing is bought; the nose does not lie anywhere, and the last part has no mesh.
    expect(stands.map((s) => [s.key, s.pose?.move_mm[0], s.piece])).toEqual([
      ['piece|wheel|1|w', 3, { part: 'wheel', copy: 1 }],
      ['piece|wheel|2|w', 70, { part: 'wheel', copy: 2 }],
    ]);
    expect(hiddenKeys(stands, new Set(['wheel']))).toEqual(['piece|wheel|1|w', 'piece|wheel|2|w']);
  });
});

describe('the ghost of a waiting change where the parts stand (F-205)', () => {
  it('shows the altered parts as modeled in Design mode', () => {
    const ghost = ghostOf('design', [mesh('nose', 'n2')], MESHES, PLACES, [change('wheel_l', 'wheel', { moves: true, after: at(5) })]);
    expect(keys(ghost.stands)).toEqual(['n2']);
  });

  it('leaves out an imported file that stays as it is, and shows one that comes or moves (F-704)', () => {
    const holding = (handle: string, ...more: PartMesh['bodies']): PartMesh => ({ ...mesh('nose', handle), bodies: [{ ...mesh('nose', handle).bodies[0]!, body: 'model', standard_part: true }, ...more] });
    const isImport = (part: string, body: string) => part === 'nose' && body === 'model';
    const own = mesh('nose', 'own').bodies;
    const ghost = (staged: PartMesh) => keys(ghostOf('design', [staged], [holding('file')], [], [], isImport).stands);
    expect(ghost(holding('file', ...own))).toEqual(['own']);
    expect(ghost(holding('moved'))).toEqual(['moved']);
    expect(keys(ghostOf('design', [holding('file')], [], [], [], isImport).stands)).toEqual(['file']);
  });

  it('shows a part that moves or gets a place with its own mesh, at the new place alone', () => {
    const changes = [
      change('wheel_l', 'wheel', { moves: true, before: at(1), after: at(5) }),
      change('wing', 'wing', { change: 'added', after: at(9) }),
      change('nose', 'nose', { change: 'removed' }),
    ];
    const ghost = ghostOf('assemble', [], MESHES, PLACES, changes);
    expect(ghost.meshes.map((m) => m.part)).toEqual(['wheel', 'wing']);
    expect(ghost.stands.map((s) => [s.key, s.pose?.move_mm[0]])).toEqual([['wheel_l|w', 5], ['wing|g', 9]]);
    // What they replace shows see-through: the place left, and the wing as modeled.
    expect(replacedBy(standsOf('assemble', MESHES, PLACES), new Set(), changes)).toEqual(['wheel_l|w', 'g']);
  });

  it('shows an altered part at each of its places, and as modeled without one', () => {
    const staged = [mesh('wheel', 'w2'), mesh('wing', 'g2')];
    const ghost = ghostOf('assemble', staged, MESHES, PLACES, []);
    expect(keys(ghost.stands)).toEqual(['wheel_l|w2', 'wheel_r|w2', 'g2']);
    expect(ghost.meshes).toEqual(staged);
    expect(replacedBy(standsOf('assemble', MESHES, PLACES), new Set(['wheel', 'wing']), [])).toEqual(['wheel_l|w', 'wheel_r|w', 'g']);
  });

  it('shows a part at a place the change mends', () => {
    // The nose stood nowhere: its new mesh shows at the place, and so does
    // the old one when only the skeleton mends it.
    const mended = [change('nose', 'nose', { after: at(7) })];
    expect(ghostOf('assemble', [mesh('nose', 'n2')], MESHES, PLACES, mended).stands.map((s) => [s.key, s.pose?.move_mm[0]])).toEqual([['nose|n2', 7]]);
    expect(keys(ghostOf('assemble', [], MESHES, PLACES, mended).stands)).toEqual(['nose|n']);
  });

  it('shows nothing for a place that only reads otherwise', () => {
    const changes = [change('wheel_l', 'wheel', { fields: [{ field: 'offset_mm', before: null, after: [0, 0, 0] }], before: at(1), after: at(1) })];
    expect(ghostOf('assemble', [], MESHES, PLACES, changes)).toEqual({ meshes: [], stands: [] });
    expect(replacedBy(standsOf('assemble', MESHES, PLACES), new Set(), changes)).toEqual([]);
  });
});

describe('one part on its plate, in Print prep (F-506)', () => {
  const on = (part: string, pose: Pose | null) => ({ part, plate: {}, pose }) as OnPlate;

  it('stands there alone, where the core lays it, without the bought parts in it', () => {
    const [wheel, ...others] = MESHES;
    const bearing = { ...wheel!.bodies[0]!, body: 'bearing', standard_part: true, handle: 'b' };
    const meshes = [{ ...wheel!, bodies: [...wheel!.bodies, bearing] }, ...others];
    expect(plateStands(meshes, on('wheel', at(3))).map((s) => [s.key, s.pose?.move_mm[0]])).toEqual([['w', 3]]);
    expect(plateStands(meshes, on('wheel', null))).toEqual([]);
    expect(plateStands(meshes, on('gone', at(3)))).toEqual([]);
    expect(plateStands(meshes, null)).toEqual([]);
  });

  it('shows the ghost of a change to its shape or to how it lies, and of no other part', () => {
    const now = on('wheel', at(3));
    const shape = plateGhost([mesh('wheel', 'w2'), mesh('nose', 'n2')], MESHES, now, on('wheel', at(4)));
    expect(shape.stands.map((s) => [s.key, s.pose?.move_mm[0]])).toEqual([['w2', 4]]);
    const turned = plateGhost([], MESHES, now, on('wheel', at(5)));
    expect(turned.stands.map((s) => [s.key, s.pose?.move_mm[0]])).toEqual([['w', 5]]);
    expect(turned.meshes.map((m) => m.part)).toEqual(['wheel']);
    expect(plateGhost([mesh('nose', 'n2')], MESHES, now, on('wheel', at(3))).stands).toEqual([]);
    expect(plateGhost([], MESHES, now, null).stands).toEqual([]);
  });
});

describe('what Analyze mode shows (F-600)', () => {
  const moves = (stands: { pose: Pose | null }[]) => stands.map((s) => s.pose?.move_mm ?? null);

  it('is one part as modeled, or all of them where they stand', () => {
    expect(keys(analyzeStands({ kind: 'part', part: 'wheel' }, MESHES, PLACES, null))).toEqual(['w']);
    expect(keys(analyzeStands({ kind: 'all' }, MESHES, PLACES, null))).toEqual(['wheel_l|w', 'wheel_r|w', 'g']);
    expect(keys(analyzeStands({ kind: 'all' }, MESHES, [], null))).toEqual(['w', 'n', 'g']);
    expect(analyzeStands(null, MESHES, PLACES, null)).toEqual([]);
  });

  it('is two parts beside each other, the second once it is known how far to move it', () => {
    const pair = { kind: 'pair', a: 'wheel', b: 'nose' } as const;
    const stands = analyzeStands(pair, MESHES, PLACES, [70, 0, -5]);
    expect(keys(stands)).toEqual(['w', 'beside|n']);
    expect(moves(stands)).toEqual([null, [70, 0, -5]]);
    expect(keys(analyzeStands(pair, MESHES, PLACES, null))).toEqual(['w']);
    // Two parts of one shape share a mesh and are two bodies all the same.
    const twins = [mesh('a', 'x'), mesh('b', 'x')];
    expect(keys(analyzeStands({ kind: 'pair', a: 'a', b: 'b' }, twins, [], [9, 0, 0]))).toEqual(['x', 'beside|x']);
  });

  it('is a part before the change, with the part after it beside it', () => {
    const subject = { kind: 'change', part: 'nose' } as const;
    expect(keys(analyzeStands(subject, MESHES, PLACES, [70, 0, 0]))).toEqual(['n']);
    const ghost = analyzeGhost(subject, [mesh('nose', 'n2'), mesh('wing', 'g2')], MESHES, [70, 0, 0]);
    expect(keys(ghost.stands)).toEqual(['beside|n2']);
    expect(moves(ghost.stands)).toEqual([[70, 0, 0]]);
    expect(ghost.meshes.map((m) => m.part)).toEqual(['nose']);
    // Another material leaves the shape as it is.
    expect(keys(analyzeGhost(subject, [], MESHES, [70, 0, 0]).stands)).toEqual(['beside|n']);
  });

  it('shows no ghost with the other tools: their values are those of the model without the change', () => {
    expect(analyzeGhost({ kind: 'all' }, [mesh('nose', 'n2')], MESHES, [70, 0, 0])).toEqual({ meshes: [], stands: [] });
  });
});

describe('what an assembly comes apart into (F-109)', () => {
  it('is each part at each place, with what is bought for it by itself', () => {
    const wheel = mesh('wheel', 'w');
    const screws = { ...wheel.bodies[0]!, body: 'screws', standard_part: true, handle: 's' };
    const rim = { ...wheel.bodies[0]!, body: 'rim', handle: 'r' };
    const stands = standsOf('assemble', [{ ...wheel, bodies: [...wheel.bodies, rim, screws] }, mesh('wing', 'g')], PLACES);
    expect(piecesOf(stands).map(({ bodies }) => keys(bodies))).toEqual([['wheel_l|w', 'wheel_l|r'], ['wheel_l|s'], ['wheel_r|w', 'wheel_r|r'], ['wheel_r|s'], ['g']]);
  });

  it('is one piece for two parts that share a body as modeled', () => {
    const pieces = piecesOf(standsOf('assemble', [mesh('left', 'x'), mesh('right', 'x')], []));
    expect(pieces.map(({ bodies }) => keys(bodies))).toEqual([['x']]);
  });
});
