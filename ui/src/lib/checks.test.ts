import { afterEach, describe, expect, it } from 'vitest';
import { checksError, facesNamed, resultDetail, resultLabel, selectionOf, statusName } from './checks';
import type { CheckResult, MadeFor, PartMesh, PartView } from './core';
import { mockChecks, worstOf } from './core/mock-checks';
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
      { body: 'main', handle: 'a', triangles: 12, faces: [['base.start'], ['base.end', 'lip.end'], ['lip.side[e1]']], edges: [] },
      { body: 'pin', handle: 'b', triangles: 12, faces: [['pin.side']], edges: [] },
    ],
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
  it('takes the first face of a body that carries each name, each face once', () => {
    expect(facesNamed(MESHES, 'bracket', ['lip.side[e1]', 'pin.side'])).toEqual([
      { handle: 'a', face: 2 },
      { handle: 'b', face: 0 },
    ]);
    // Two names of one face select it once.
    expect(facesNamed(MESHES, 'bracket', ['base.end', 'lip.end'])).toEqual([{ handle: 'a', face: 1 }]);
    expect(facesNamed(MESHES, 'bracket', ['gone'])).toEqual([]);
    expect(facesNamed(MESHES, 'other', ['base.start'])).toEqual([]);
  });

  it('selects the first face alone and adds the others', () => {
    expect(selectionOf([{ handle: 'a', face: 2 }, { handle: 'b', face: 0 }])).toEqual([
      { target: { face: { handle: 'a', face: 2 } }, add: false },
      { target: { face: { handle: 'b', face: 0 } }, add: true },
    ]);
  });
});

describe("the mocked core's checks", () => {
  it('passes a box, and says why a failed, empty or unaimed part has no results', () => {
    const failed: PartMesh = { part: 'lid', state: 'failed', bodies: [], error: 'base: distance_mm must be more than 0 mm' };
    const empty: PartMesh = { part: 'sketch_only', state: 'ready', bodies: [], error: null };
    const loose: PartMesh = { ...MESHES[0]!, part: 'loose' };
    const parts: PartView[] = ['bracket', 'lid', 'sketch_only', 'loose'].map((id) => ({
      id,
      made_for: id === 'loose' ? null : P1S,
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
