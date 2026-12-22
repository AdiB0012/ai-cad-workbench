import { afterEach, describe, expect, it } from 'vitest';
import { checksError, facesNamed, resultDetail, resultLabel, selectionOf, statusName } from './checks';
import type { CheckResult, MadeFor, PartMesh, PartView } from './core';
import { mockChecks, worstOf } from './core/mock-checks';
import { MOCK_MODELED } from './core/mock-lifecycle';
import { setLocale } from './i18n/index.svelte';

const P1S: MadeFor = {
  name: 'bambu_lab_p1s_0_4_stainless_steel_textured_pei_pla',
  own: false,
  target: {
    printer: { id: 'bambu-lab-p1s', name: 'Bambu Lab P1S' },
    nozzle_mm: 0.4,
    nozzle_material: 'stainless_steel',
    plate: { id: 'textured_pei', name: 'Bambu Textured PEI Plate' },
    material: { id: 'pla', name: 'PLA' },
    calibrated: false,
  },
  error: null,
  kept: null,
};

const MESHES: PartMesh[] = [
  {
    part: 'bracket',
    state: 'ready',
    error: null,
    bodies: [
      { body: 'main', standard_part: false, handle: 'a', triangles: 12, faces: [['base.start'], ['base.end', 'lip.end'], ['lip.side[e1]']], edges: [] },
      { body: 'pin', standard_part: false, handle: 'b', triangles: 12, faces: [['pin.side']], edges: [] },
    ],
  },
];

/** A ledge whose underside is cut in two: both pieces carry its name. */
const LEDGE: PartMesh[] = [
  {
    part: 'ledge',
    state: 'ready',
    error: null,
    bodies: [{ body: 'main', standard_part: false, handle: 'l', triangles: 12, faces: [['slab.start'], ['slab.start'], ['slab.end']], edges: [] }],
  },
];

describe('the words for a check result (F-504)', () => {
  afterEach(() => setLocale('en'));

  it('names an overhang past its limit by its angle, and the faces it found', () => {
    const warn: CheckResult = { check: 'overhang', status: 'warn', angle_deg: 63.43, limit_deg: 45, faces: ['lip.side[e1]'] };
    expect(resultLabel(warn)).toBe('Overhang 63.4°');
    expect(resultDetail(warn)).toBe('lip.side[e1] hangs over more than 45° from vertical and may need support.');
    expect(resultDetail({ ...warn, faces: ['lip.start', 'lip.side[e1]'] })).toBe(
      'lip.start, lip.side[e1] hang over more than 45° from vertical and may need support.',
    );
    expect(resultDetail({ ...warn, faces: [] })).toBe(
      'A face without a name hangs over more than 45° from vertical and may need support.',
    );
    expect(statusName('warn')).toBe('Warning');
  });

  it('says how steep the steepest overhang is when it passes', () => {
    const pass: CheckResult = { check: 'overhang', status: 'pass', angle_deg: 30, limit_deg: 45, faces: [] };
    expect(resultLabel(pass)).toBe('Overhangs');
    expect(resultDetail(pass)).toBe('The steepest overhang is 30° from vertical; up to 45° prints without support.');
    expect(resultDetail({ ...pass, angle_deg: 0 })).toBe('Nothing hangs over more than 45° from vertical.');
  });

  it('gives lengths to 0.01 mm (NF-21)', () => {
    expect(resultDetail({ check: 'min_wall', status: 'warn', value_mm: 0.6, limit_mm: 0.84 })).toBe(
      '0.60 mm, at least 0.84 mm needed.',
    );
    expect(resultDetail({ check: 'build_volume', status: 'fail', excess_mm: [12, 0, 5.5] })).toBe(
      'Too big by 12.00 × 0.00 × 5.50 mm.',
    );
    expect(resultDetail({ check: 'build_volume', status: 'pass', excess_mm: [0, 0, 0] })).toBe('');
  });

  it("speaks the window's language (NF-19)", () => {
    setLocale('de');
    expect(resultLabel({ check: 'overhang', status: 'fail', angle_deg: 90, limit_deg: 45 })).toBe('Überhang 90°');
    expect(resultDetail({ check: 'min_wall', status: 'warn', value_mm: 0.6, limit_mm: 0.84 })).toBe(
      '0,60 mm, mindestens 0,84 mm nötig.',
    );
    expect(statusName('pass')).toBe('Bestanden');
  });

  it('says why a part was not checked, with the core words where they help', () => {
    expect(checksError({ code: 'no_target', detail: 'x' })).toBe('Not checked: it is made for no printer yet.');
    expect(checksError({ code: 'check_failed', detail: 'the part has no body to check' })).toBe(
      'A check could not run: the part has no body to check.',
    );
    expect(checksError({ code: 'something_new', detail: 'as the core says' })).toBe('as the core says');
  });
});

describe('a finding finds its faces in the meshes', () => {
  it('frames every face that carries a name, each face once', () => {
    expect(facesNamed(MESHES, 'bracket', ['lip.side[e1]', 'pin.side'])).toEqual([
      { handle: 'a', face: 2 },
      { handle: 'b', face: 0 },
    ]);
    // Two names of one face frame it once.
    expect(facesNamed(MESHES, 'bracket', ['base.end', 'lip.end'])).toEqual([{ handle: 'a', face: 1 }]);
    expect(facesNamed(MESHES, 'bracket', ['gone'])).toEqual([]);
    expect(facesNamed(MESHES, 'other', ['base.start'])).toEqual([]);
    // A name two faces carry, such as both sides of a ledge, frames both.
    expect(facesNamed(LEDGE, 'ledge', ['slab.start'])).toEqual([
      { handle: 'l', face: 0 },
      { handle: 'l', face: 1 },
    ]);
  });

  it('selects each name once, the first alone and the others added', () => {
    expect(selectionOf(MESHES, 'bracket', ['lip.side[e1]', 'pin.side'])).toEqual([
      { target: { face: { handle: 'a', face: 2 } }, add: false },
      { target: { face: { handle: 'b', face: 0 } }, add: true },
    ]);
    // One click selects a name both sides of the ledge carry.
    expect(selectionOf(LEDGE, 'ledge', ['slab.start'])).toEqual([
      { target: { face: { handle: 'l', face: 0 } }, add: false },
    ]);
    expect(selectionOf(MESHES, 'bracket', ['gone'])).toEqual([]);
  });

  it("clicks the face whose click selects the name, and never a selected name twice", () => {
    // Face 0 also carries `cut.end`, which fewer faces carry, so a click on
    // it selects `cut.end`: `slab.start` is selected through face 1.
    const cut: PartMesh[] = [{
      ...LEDGE[0]!,
      bodies: [{ ...LEDGE[0]!.bodies[0]!, faces: [['slab.start', 'cut.end'], ['slab.start'], ['slab.end']] }],
    }];
    expect(selectionOf(cut, 'ledge', ['slab.start', 'cut.end'])).toEqual([
      { target: { face: { handle: 'l', face: 1 } }, add: false },
      { target: { face: { handle: 'l', face: 0 } }, add: true },
    ]);
    // A name no click selects goes through each face that carries it, by
    // the names those clicks select, each once.
    const shared: PartMesh[] = [{
      ...LEDGE[0]!,
      bodies: [{ ...LEDGE[0]!.bodies[0]!, faces: [['wide', 'a.end'], ['wide', 'b.end'], ['wide', 'b.end']] }],
    }];
    expect(selectionOf(shared, 'ledge', ['wide'])).toEqual([
      { target: { face: { handle: 'l', face: 0 } }, add: false },
      { target: { face: { handle: 'l', face: 1 } }, add: true },
    ]);
  });
});

describe("the mocked core's checks", () => {
  it('passes a box, and says why a failed, empty or unaimed part has no results', () => {
    const failed: PartMesh = { part: 'lid', state: 'failed', bodies: [], error: 'base: distance_mm must be more than 0 mm' };
    // A part of standard parts only has no body to check (F-401).
    const empty: PartMesh = {
      part: 'sketch_only',
      state: 'ready',
      bodies: [{ body: 'screws', standard_part: true, handle: 's', triangles: 12, faces: [['screws[a].head']], edges: [] }],
      error: null,
    };
    const loose: PartMesh = { ...MESHES[0]!, part: 'loose' };
    const parts: PartView[] = ['bracket', 'lid', 'sketch_only', 'loose'].map((id) => ({
      id,
      made_for: id === 'loose' ? null : P1S,
      lifecycle: MOCK_MODELED,
      aliases: {},
      features: [],
    }));
    const [bracket, lid, sketch, unaimed] = mockChecks([...MESHES, failed, empty, loose], parts, new Map());
    expect(bracket!.worst).toBe('pass');
    expect(bracket!.made_for).toEqual(P1S);
    expect(bracket!.results[0]!.check).toBe('overhang');
    expect(lid!.state).toBe('unchecked');
    expect(lid!.error?.code).toBe('not_built');
    expect(sketch!.error?.code).toBe('check_failed');
    expect(unaimed!.state).toBe('unchecked');
    expect(unaimed!.error?.code).toBe('no_target');
  });

  it('takes the worst status as the core does', () => {
    expect(worstOf([])).toBeNull();
    expect(
      worstOf([
        { check: 'overhang', status: 'warn' },
        { check: 'build_volume', status: 'fail' },
        { check: 'min_wall', status: 'pass' },
      ]),
    ).toBe('fail');
  });
});
