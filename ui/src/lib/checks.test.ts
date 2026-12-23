import { afterEach, describe, expect, it } from 'vitest';
import { standsOf } from './viewport/stands';
import { checksError, facesNamed, notCheckedDetail, resultDetail, resultLabel, selectionOf, statusName } from './checks';
import type { CheckResult, MadeFor, PartMesh, PartView } from './core';
import { mockChecks, mockVolume, worstOf } from './core/mock-checks';
import type { MockBox } from './core/mock-mesh';
import { MockPrinters } from './core/mock-printers';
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

/** The usable volume of a built-in printer, as the core's printers slice gives it. */
const usableOf = (id: string) => new MockPrinters().view().printers.find((p) => p.id === id)?.profile?.usable;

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

  it('names a wall thinner than its limit, and the faces on both its sides', () => {
    const warn: CheckResult = {
      check: 'min_wall',
      status: 'warn',
      value_mm: 0.6,
      limit_mm: 0.84,
      faces: ['rib.side[a]'],
    };
    expect(resultLabel(warn)).toBe('Wall 0.60 mm');
    expect(resultDetail(warn)).toBe('rib.side[a] is thinner than 0.84 mm, 0.60 mm at the thinnest, and may print weak.');
    expect(resultDetail({ ...warn, faces: ['rib.side[a]', 'rib.side[c]'] })).toBe(
      'rib.side[a], rib.side[c] are thinner than 0.84 mm, 0.60 mm at the thinnest, and may print weak.',
    );
    expect(resultDetail({ ...warn, faces: [] })).toBe(
      'A wall without a name is thinner than 0.84 mm, 0.60 mm at the thinnest, and may print weak.',
    );
    const pass: CheckResult = { check: 'min_wall', status: 'pass', value_mm: 4, limit_mm: 0.84, faces: [] };
    expect(resultLabel(pass)).toBe('Minimum wall');
    expect(resultDetail(pass)).toBe('The thinnest wall is 4.00 mm; from 0.84 mm a wall prints well.');
    // No face stands like a wall, or each ray met a corner: the core measures nothing.
    expect(resultDetail({ check: 'min_wall', status: 'pass', limit_mm: 0.84, faces: [] })).toBe(
      'No wall is thinner than 0.84 mm.',
    );
    expect(resultDetail({ check: 'smallest_feature', status: 'pass', limit_mm: 0.4, faces: [] })).toBe(
      "No detail is thinner than the nozzle's 0.40 mm.",
    );
  });

  it('names a detail too thin for the nozzle, which does not print', () => {
    const fail: CheckResult = {
      check: 'smallest_feature',
      status: 'fail',
      value_mm: 0.3,
      limit_mm: 0.4,
      faces: ['fin.start', 'fin.end'],
    };
    expect(resultLabel(fail)).toBe('Detail 0.30 mm');
    expect(resultDetail(fail)).toBe(
      "fin.start, fin.end are thinner than the nozzle's 0.40 mm, 0.30 mm at the thinnest, and do not print.",
    );
    expect(resultDetail({ ...fail, faces: ['fin.start'] })).toBe(
      "fin.start is thinner than the nozzle's 0.40 mm, 0.30 mm at the thinnest, and does not print.",
    );
    expect(resultDetail({ ...fail, status: 'pass', value_mm: 4, faces: [] })).toBe(
      'The thinnest detail is 4.00 mm; the nozzle draws down to 0.40 mm.',
    );
    expect(statusName('fail')).toBe('Fail');
  });

  it('says why a check did not run in the core words', () => {
    expect(notCheckedDetail('the line width of the Voron 2.4 is not known')).toBe(
      'Not checked: the line width of the Voron 2.4 is not known.',
    );
  });

  it('gives lengths to 0.01 mm (NF-21)', () => {
    expect(resultDetail({ check: 'min_wall', status: 'warn', value_mm: 0.6, limit_mm: 0.84 })).toBe(
      'A wall without a name is thinner than 0.84 mm, 0.60 mm at the thinnest, and may print weak.',
    );
  });

  it('gives a part that is too big its excess along each axis that does not fit (F-802, AC-14)', () => {
    const fail: CheckResult = {
      check: 'build_volume',
      status: 'fail',
      excess_mm: [12, 0, 5.5],
      size_mm: [268, 80, 255.5],
      usable_mm: [256, 256, 250],
    };
    expect(resultLabel(fail)).toBe('Too big for the printer');
    expect(resultDetail(fail)).toBe(
      'Too big by 12.00 mm along X and 5.50 mm along Z. The part measures 268 × 80 × 255.5 mm; the printer takes 256 × 256 × 250 mm.',
    );
    // One axis, without the box, and an excess below what the window shows.
    expect(resultDetail({ check: 'build_volume', status: 'fail', excess_mm: [0, 31.25, 0] })).toBe('Too big by 31.25 mm along Y.');
    expect(resultDetail({ check: 'build_volume', status: 'fail', excess_mm: [0.002, 0, 0] })).toBe(
      'Too big by less than 0.01 mm along X.',
    );
  });

  it('says how a part that fits sits in the usable volume', () => {
    const pass: CheckResult = { check: 'build_volume', status: 'pass', size_mm: [120, 80, 20.25], usable_mm: [256, 256, 250] };
    expect(resultLabel(pass)).toBe('Fits the printer');
    expect(resultDetail(pass)).toBe('The part measures 120 × 80 × 20.25 mm and fits the printer’s 256 × 256 × 250 mm.');
    expect(resultDetail({ ...pass, size_mm: [200, 280, 10], usable_mm: [300, 256, 250], turned: true })).toBe(
      'The part measures 200 × 280 × 10 mm and fits the printer’s 300 × 256 × 250 mm once turned a quarter turn on the plate.',
    );
    expect(resultDetail({ check: 'build_volume', status: 'pass' })).toBe('');
  });

  it('names the exclusion zones that leave a part no place, as text (F-810)', () => {
    const warn: CheckResult = {
      check: 'build_volume',
      status: 'warn',
      size_mm: [250, 250, 10],
      usable_mm: [256, 256, 250],
      zones: ['Filament cutter stopper'],
    };
    expect(resultLabel(warn)).toBe('Fits the printer');
    expect(resultDetail(warn)).toBe(
      'The part measures 250 × 250 × 10 mm and fits the printer’s 256 × 256 × 250 mm, but finds no place on the plate clear of the exclusion zone “Filament cutter stopper”. It fits only if its outline clears it.',
    );
    // Too big as modeled, turned it meets only the zone: the words say it is turned.
    expect(resultDetail({ ...warn, size_mm: [200, 280, 10], usable_mm: [300, 256, 250], turned: true })).toBe(
      'The part measures 200 × 280 × 10 mm and fits the printer’s 300 × 256 × 250 mm once turned a quarter turn on the plate, but then finds no place clear of the exclusion zone “Filament cutter stopper”. It fits only if its outline clears it.',
    );
    expect(resultDetail({ ...warn, zones: ['front left', '<b>back</b>'] })).toBe(
      'The part measures 250 × 250 × 10 mm and fits the printer’s 256 × 256 × 250 mm, but finds no place on the plate clear of the exclusion zones “front left” and “<b>back</b>”. It fits only if its outline clears them.',
    );
  });

  it("speaks the window's language (NF-19)", () => {
    setLocale('de');
    expect(resultLabel({ check: 'overhang', status: 'fail', angle_deg: 90, limit_deg: 45 })).toBe('Überhang 90°');
    expect(resultLabel({ check: 'min_wall', status: 'warn', value_mm: 0.6, limit_mm: 0.84 })).toBe('Wand 0,60 mm');
    expect(resultDetail({ check: 'min_wall', status: 'warn', value_mm: 0.6, limit_mm: 0.84, faces: ['rib.side[a]'] })).toBe(
      'rib.side[a] ist dünner als 0,84 mm, an der dünnsten Stelle 0,60 mm, und wird vielleicht schwach gedruckt.',
    );
    expect(notCheckedDetail('the line width is not known')).toBe('Nicht geprüft: the line width is not known.');
    expect(statusName('pass')).toBe('Bestanden');
    const fail: CheckResult = {
      check: 'build_volume',
      status: 'fail',
      excess_mm: [12, 0, 5.5],
      size_mm: [268, 80, 255.5],
      usable_mm: [256, 256, 250],
    };
    expect(resultLabel(fail)).toBe('Zu groß für den Drucker');
    expect(resultDetail(fail)).toBe(
      'Zu groß um 12,00 mm in X und 5,50 mm in Z. Das Teil misst 268 × 80 × 255,5 mm; der Drucker fasst 256 × 256 × 250 mm.',
    );
    expect(resultDetail({ ...fail, status: 'warn', excess_mm: undefined, size_mm: [250, 250, 10], zones: ['Filament cutter stopper'] })).toBe(
      'Das Teil misst 250 × 250 × 10 mm und passt in die 256 × 256 × 250 mm des Druckers, findet auf der Platte aber keinen Platz außerhalb des Sperrbereichs „Filament cutter stopper“. Es passt nur, wenn sein Umriss den Bereich frei lässt.',
    );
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
    expect(facesNamed(standsOf('design', MESHES, []), 'bracket', ['lip.side[e1]', 'pin.side'])).toEqual([
      { body: 'a', face: 2 },
      { body: 'b', face: 0 },
    ]);
    // Two names of one face frame it once.
    expect(facesNamed(standsOf('design', MESHES, []), 'bracket', ['base.end', 'lip.end'])).toEqual([{ body: 'a', face: 1 }]);
    expect(facesNamed(standsOf('design', MESHES, []), 'bracket', ['gone'])).toEqual([]);
    expect(facesNamed(standsOf('design', MESHES, []), 'other', ['base.start'])).toEqual([]);
    // A name two faces carry, such as both sides of a ledge, frames both.
    expect(facesNamed(standsOf('design', LEDGE, []), 'ledge', ['slab.start'])).toEqual([
      { body: 'l', face: 0 },
      { body: 'l', face: 1 },
    ]);
  });

  it('selects each name once, the first alone and the others added', () => {
    expect(selectionOf(MESHES, 'bracket', ['lip.side[e1]', 'pin.side'])).toEqual([
      { target: { face: { handle: 'a', face: 2, part: 'bracket' } }, add: false },
      { target: { face: { handle: 'b', face: 0, part: 'bracket' } }, add: true },
    ]);
    // One click selects a name both sides of the ledge carry.
    expect(selectionOf(LEDGE, 'ledge', ['slab.start'])).toEqual([
      { target: { face: { handle: 'l', face: 0, part: 'ledge' } }, add: false },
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
      { target: { face: { handle: 'l', face: 1, part: 'ledge' } }, add: false },
      { target: { face: { handle: 'l', face: 0, part: 'ledge' } }, add: true },
    ]);
    // A name no click selects goes through each face that carries it, by
    // the names those clicks select, each once.
    const shared: PartMesh[] = [{
      ...LEDGE[0]!,
      bodies: [{ ...LEDGE[0]!.bodies[0]!, faces: [['wide', 'a.end'], ['wide', 'b.end'], ['wide', 'b.end']] }],
    }];
    expect(selectionOf(shared, 'ledge', ['wide'])).toEqual([
      { target: { face: { handle: 'l', face: 0, part: 'ledge' } }, add: false },
      { target: { face: { handle: 'l', face: 1, part: 'ledge' } }, add: true },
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
      weight: null,
      lifecycle: MOCK_MODELED,
      aliases: {},
      features: [],
      prints: [],
      fits_off: [],
    }));
    const boxes = new Map<string, MockBox>([['bracket', { feature: 'base', min: [-30, -20, 0], max: [30, 20, 4] }]]);
    const [bracket, lid, sketch, unaimed] = mockChecks([...MESHES, failed, empty, loose], parts, boxes, usableOf, new Map());
    expect(bracket!.worst).toBe('pass');
    expect(bracket!.made_for).toEqual(P1S);
    expect(bracket!.results.map((r) => r.check)).toEqual(['overhang', 'min_wall', 'smallest_feature', 'build_volume']);
    expect(bracket!.results.slice(0, 3).map((r) => [r.status, r.limit_deg ?? r.limit_mm])).toEqual([
      ['pass', 45],
      ['pass', 0.84],
      ['pass', 0.4],
    ]);
    expect(bracket!.results[3]).toEqual({ check: 'build_volume', status: 'pass', size_mm: [60, 40, 4], usable_mm: [256, 256, 250] });
    expect(bracket!.not_checked).toEqual([]);
    expect(lid!.state).toBe('unchecked');
    expect(lid!.error?.code).toBe('not_built');
    expect(sketch!.error?.code).toBe('check_failed');
    expect(unaimed!.state).toBe('unchecked');
    expect(unaimed!.error?.code).toBe('no_target');
  });

  it('reports what a test made a part find, and the checks that could not run', () => {
    const parts: PartView[] = [{ id: 'bracket', made_for: P1S, lifecycle: MOCK_MODELED, aliases: {}, features: [], prints: [], fits_off: [], weight: null }];
    const found = new Map([
      [
        'bracket',
        {
          results: [{ check: 'overhang', status: 'pass', angle_deg: 0, limit_deg: 45, faces: [] } as CheckResult],
          not_checked: [{ check: 'min_wall' as const, reason: 'the line width is not known' }],
        },
      ],
    ]);
    const [bracket] = mockChecks(MESHES, parts, new Map(), usableOf, found);
    expect(bracket!.results).toHaveLength(1);
    expect(bracket!.not_checked).toEqual([{ check: 'min_wall', reason: 'the line width is not known' }]);
    expect(bracket!.worst).toBe('pass');
  });

  it("works out the fit in the usable volume as the core's Usable::fit does", () => {
    const p1s = usableOf('bambu-lab-p1s')!;
    expect(mockVolume(p1s, [268, 80, 255.5])).toEqual({
      check: 'build_volume',
      status: 'fail',
      excess_mm: [12, 0, 5.5],
      size_mm: [268, 80, 255.5],
      usable_mm: [256, 256, 250],
    });
    // At its limit, within the slack, a length fits.
    expect(mockVolume(p1s, [230, 228, 250 + 5e-7]).status).toBe('pass');
    // The cutter corner leaves a 250 mm square no place, either way round.
    expect(mockVolume(p1s, [250, 250, 10])).toEqual({
      check: 'build_volume',
      status: 'warn',
      size_mm: [250, 250, 10],
      usable_mm: [256, 256, 250],
      zones: ['Filament cutter stopper'],
    });
    // 240 x 230 clears the corner only turned: x 18 to 248, y 0 to 240.
    expect(mockVolume(p1s, [240, 230, 10])).toMatchObject({ status: 'pass', turned: true });
    // Too big as modeled, and turned it meets only the cutter corner.
    const long = { ...p1s, x_mm: 300 };
    expect(mockVolume(long, [250, 290, 10])).toMatchObject({ status: 'warn', turned: true, zones: ['Filament cutter stopper'] });
    // A margin and a plate that is not square.
    const wide = { ...p1s, x_mm: 300, edge_margin_mm: 5, exclusion_zones: [] };
    expect(mockVolume(wide, [200, 280, 10])).toMatchObject({ status: 'pass', turned: true });
    // Too big either way round, the excess is given as modeled.
    expect(mockVolume(wide, [200, 300, 10])).toEqual({
      check: 'build_volume',
      status: 'fail',
      excess_mm: [0, 54, 0],
      size_mm: [200, 300, 10],
      usable_mm: [290, 246, 250],
    });
    expect(mockVolume(wide, [200, 246, 10])).toMatchObject({ status: 'pass' });
    expect(mockVolume(wide, [246, 200, 10]).turned).toBeUndefined();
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
