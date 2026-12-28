import { afterEach, describe, expect, it } from 'vitest';
import type { FeatureView, FitFlag, FitTableView, MadeFor, MaterialValues, PartView } from './core';
import { mockApplyCalibration, mockFitFlag, pinnedNew, takesFits, type Library } from './core/mock-calibration';
import { MOCK_MODELED } from './core/mock-lifecycle';
import { mockSetTarget } from './core/mock-targets';
import {
  dimension,
  featureLine,
  featureOfFace,
  fitKind,
  fitOrigin,
  fitsDetail,
  fitsLabel,
  fitsStep,
  openCalibrationOf,
  partSizeLine,
  saidLine,
  sizeLine,
  waitingDetail,
} from './fits';
import { setLocale } from './i18n/index.svelte';
import { readable } from './names.svelte';

const PETG: MadeFor = {
  name: 'bambu_lab_p1s_0_4_stainless_steel_textured_pei_petg',
  own: false,
  target: {
    printer: { id: 'bambu-lab-p1s', name: 'Bambu Lab P1S' },
    nozzle_mm: 0.4,
    nozzle_material: 'stainless_steel',
    plate: { id: 'textured_pei', name: 'Bambu Textured PEI Plate' },
    material: { id: 'petg', name: 'PETG' },
    calibrated: false,
  },
  error: null,
  kept: null,
};

function feature(id: string, kind: string, inputs: FeatureView['inputs'], suppressed = false): FeatureView {
  return { id, name: readable(id), kind, suppressed, inputs: { id, ...inputs }, settable: true, sizes: [], gist: null, worked: [], intent: null };
}

const CORNERS = [
  { id: 'c1', at_mm: [-24, -14] },
  { id: 'c2', at_mm: [24, -14] },
];

function part(id: string, features: FeatureView[], made_for: MadeFor | null = PETG): PartView {
  return { id, name: readable(id), bought: false, made_for, lifecycle: MOCK_MODELED, aliases: {}, features, prints: [], fits_off: [], weight: null };
}

const LID = part('lid', [
  feature('plate', 'extrude', { profile: 'outline', distance_mm: 8 }),
  feature('inserts', 'hole', { kind: 'heat_insert', size: 'M3', at: CORNERS }),
]);

/** The default table of the P1S with PETG, and a calibration of it, as the fits slice holds them. */
const TABLE: FitTableView = {
  printer: 'bambu-lab-p1s',
  material: 'petg',
  calibrated: false,
  corrected: false,
  default_of: null,
  press_mm: 0.1,
  sliding_mm: 0.25,
  loose_mm: 0.4,
  hole_shrink_mm: 0.186,
  not_measured: {},
  sources: [],
  unreadable: null,
};
const CALIBRATED: FitTableView = { ...TABLE, calibrated: true, press_mm: 0.05, sliding_mm: 0.15, hole_shrink_mm: 0.1 };
/** The built-in PETG, and a copy of it the user added, which builds with PETG's tables. */
const MATERIALS: Library['materials'] = [
  { id: 'petg', values: { name: 'PETG' } as MaterialValues, fit_material: null },
  { id: 'user-red', values: { name: 'Red PETG' } as MaterialValues, fit_material: 'petg' },
];
const EMPTY: Library = { calibrated: new Map(), materials: MATERIALS };
const LIBRARY: Library = { calibrated: new Map([['bambu-lab-p1s petg', CALIBRATED]]), materials: MATERIALS };
const defaultOf = () => TABLE;
/** A project of these parts, made for PETG. */
const project = (...parts: PartView[]) => ({ parts, made_for: PETG });
/** What the clip is made for: the copy of PETG. */
const RED: MadeFor = {
  ...PETG,
  name: PETG.name.replace('petg', 'user_red'),
  own: true,
  target: { ...PETG.target!, material: { id: 'user-red', name: 'Red PETG' } },
};

describe('the flag on default fits (F-501)', () => {
  afterEach(() => setLocale('en'));

  it('flags the features that take a fit table: holes by kind and the female ends of joints', () => {
    expect(takesFits(feature('a', 'hole', { kind: 'heat_insert', size: 'M3' }))).toBe(true);
    expect(takesFits(feature('b', 'hole', { kind: 'clearance', size: 'M3' }))).toBe(true);
    expect(takesFits(feature('c', 'hole', { kind: 'plain', diameter_mm: 3 }))).toBe(false);
    expect(takesFits(feature('d', 'hole', { kind: 'heat_insert', size: 'M3' }, true))).toBe(false);
    expect(takesFits(feature('e', 'pin', { end: 'hole' }))).toBe(true);
    expect(takesFits(feature('f', 'alignment_pin', { end: 'pin' }))).toBe(false);
    expect(takesFits(feature('g', 'dovetail', { end: 'slot' }))).toBe(true);
    expect(takesFits(feature('h', 'dovetail', { end: 'tail' }))).toBe(false);
    expect(takesFits(feature('i', 'snap_fit', { end: 'catch' }))).toBe(true);
    expect(takesFits(feature('j', 'snap_fit', { end: 'hook' }))).toBe(false);
    expect(takesFits(feature('k', 'split_joint', { shape: 'lap', end: 'socket' }))).toBe(true);
    expect(takesFits(feature('l', 'split_joint', { shape: 'lap', end: 'plug' }))).toBe(false);
    // A glue tab is a plug, and keeps the fit from the other piece's wall.
    expect(takesFits(feature('m', 'split_joint', { shape: 'tab', end: 'plug' }))).toBe(true);
  });

  it('flags a part until it pins the calibration of the library', () => {
    expect(mockFitFlag(LID, project(LID), EMPTY)).toEqual({
      features: ['inserts'],
      fit_source: 'default:bambu-lab-p1s/petg',
      material: 'PETG',
      calibrated: false,
      open: [],
      ready: [],
      ready_corrected: false,
    });
    expect(mockFitFlag(LID, project(LID), LIBRARY)?.ready).toEqual([PETG.name]);
    // A part with no fit-table number, or with no target, is never flagged.
    const cover = part('cover', [feature('h', 'hole', { kind: 'plain', diameter_mm: 3.4 })]);
    expect(mockFitFlag(cover, project(cover), LIBRARY)).toBeNull();
    const loose = part('loose', LID.features, null);
    expect(mockFitFlag(loose, project(loose), LIBRARY)).toBeNull();

    const moved = mockApplyCalibration({}, project(LID), LIBRARY, defaultOf);
    if ('why' in moved) throw new Error(moved.why);
    const [lid] = moved.model.parts;
    expect(mockFitFlag(lid!, moved.model, LIBRARY)).toBeNull();
    // Another calibration flags it again.
    const other: Library = { ...LIBRARY, calibrated: new Map([['bambu-lab-p1s petg', { ...CALIBRATED, hole_shrink_mm: 0.15 }]]) };
    expect(mockFitFlag(lid!, moved.model, other)).toMatchObject({ calibrated: true, ready: [PETG.name] });
  });

  it('flags a hole whose correction was made at another size, as it takes the table again (F-904)', () => {
    const corrected = (at_mm: number) => mockFitFlag(LID, project(LID), EMPTY, { 'lid/inserts': { per_side: 0.25, at_mm } });
    expect(corrected(4)).toBeNull();
    expect(corrected(5.6)?.features).toEqual(['inserts']);
  });

  it('finds the calibration of a material the user added by the material it builds with', () => {
    const clip = part('clip', LID.features, RED);
    const model = project(LID, clip);
    // The row names the material to calibrate, not the copy.
    expect(mockFitFlag(clip, model, EMPTY)).toMatchObject({ fit_source: 'default:bambu-lab-p1s/petg', material: 'PETG', ready: [], ready_corrected: false });
    // One calibration covers both, so both parts' buttons move both targets.
    expect(mockFitFlag(clip, model, LIBRARY)?.ready).toEqual([PETG.name, RED.name]);
    expect(mockFitFlag(LID, model, LIBRARY)?.ready).toEqual([PETG.name, RED.name]);
    const moved = mockApplyCalibration({ targets: [RED.name] }, model, LIBRARY, defaultOf);
    if ('why' in moved) throw new Error(moved.why);
    expect(moved.measure.parts).toEqual(['clip']);
    expect(moved.measure.targets[0]).toMatchObject({ was: 'default:bambu-lab-p1s/petg', fit_source: 'calibrated:bambu-lab-p1s/petg' });
  });

  it('pins the calibration on a target set after it, and keeps what a held target pins', () => {
    const offered = {
      printers: [
        {
          id: 'bambu-lab-p1s',
          name: 'Bambu Lab P1S',
          nozzles: [{ diameter_mm: 0.4, material: 'stainless_steel' as const, included: true }],
          plates: [{ id: 'textured_pei', name: 'Bambu Textured PEI Plate', included: true }],
        },
      ],
      materials: [PETG.target!.material, RED.target!.material],
    };
    const pinNew = (made: MadeFor) => pinnedNew(made, LIBRARY).made;
    const set = (material: string) => mockSetTarget({ part: 'lid', material }, project(LID), offered, pinNew);
    expect(set('user-red')).toMatchObject({ made: { name: RED.name, own: true, target: { calibrated: true } } });
    expect(set('petg')).toMatchObject({ made: { name: PETG.name, own: true, target: { calibrated: false } } });
  });

  it('moves only the fit table, lists each size it changes, and refuses when there is nothing to move to', () => {
    const moved = mockApplyCalibration({}, project(LID), LIBRARY, defaultOf);
    if ('why' in moved) throw new Error(moved.why);
    expect(moved.measure).toEqual({
      targets: [
        {
          target: PETG.name,
          made_for: 'Bambu Lab P1S · 0.4 mm nozzle · PETG · Bambu Textured PEI Plate',
          was: 'default:bambu-lab-p1s/petg',
          fit_source: 'calibrated:bambu-lab-p1s/petg',
        },
      ],
      parts: ['lid'],
      sizes: [{ part: 'lid', feature: 'inserts', size: 'diameter_mm', was_mm: 4.404, now_mm: 4.217 }],
    });
    expect(moved.affected).toEqual(['lid']);
    expect(moved.model.made_for?.target).toEqual({ ...PETG.target, calibrated: true });

    expect(mockApplyCalibration({}, project(LID), EMPTY, defaultOf)).toEqual({
      field: 'targets',
      why: "the library holds no calibration that the project's targets do not pin already: calibrate their printer and material first (Settings, Printers and calibration)",
    });
    expect(mockApplyCalibration({ targets: ['other'] }, project(LID), LIBRARY, defaultOf)).toMatchObject({
      field: 'targets',
    });
  });

  it('words the flag by what the features are, and what the user can do next', () => {
    const flag: FitFlag = {
      features: ['inserts'],
      fit_source: 'default:bambu-lab-p1s/petg',
      material: 'PETG',
      calibrated: false,
      open: [],
      ready: [],
      ready_corrected: false,
    };
    expect(fitsLabel(flag)).toBe('Default fits');
    expect(fitsDetail(flag, LID, PETG)).toBe(
      'Heat-insert holes use the uncalibrated PETG fit table. Print the fit coupon to measure your printer.',
    );
    const one = part('lid', [feature('seat', 'hole', { kind: 'bearing_seat', size: '608', at: [CORNERS[0]!] })]);
    const seat = { ...flag, features: ['seat'], ready: [PETG.name] };
    expect(fitsDetail(seat, one, PETG)).toBe('Bearing seat uses the uncalibrated PETG fit table. Your calibration is ready to use.');
    // A pattern or a mirror makes more of it.
    const ring = feature('ring', 'pattern', { features: ['seat'], polar: { count: 4 } });
    expect(fitsDetail(seat, { ...one, features: [...one.features, ring] }, PETG)).toMatch(/^Bearing seats use /);
    expect(fitsDetail(seat, { ...one, features: [...one.features, { ...ring, suppressed: true }] }, PETG)).toMatch(/^Bearing seat uses /);
    const other = { ...flag, calibrated: true, ready: [PETG.name] };
    expect(fitsLabel(other)).toBe('Different calibration');
    // A feature the part no longer lists goes by its id.
    expect(fitsDetail({ ...other, features: ['inserts', 'gone'] }, LID, PETG)).toBe(
      'Heat-insert holes and “Gone” use another PETG calibration than the one in Settings. You can move to the one in Settings.',
    );
    // A coupon does not help a target that cannot be used.
    const broken: MadeFor = { ...PETG, target: null, error: 'the plate is unknown' };
    expect([fitsStep(flag, PETG), fitsStep(other, PETG), fitsStep(flag, broken)]).toEqual(['coupon', 'apply', 'target']);
    expect(fitsDetail(flag, LID, broken)).toBe(
      'Heat-insert holes use the uncalibrated PETG fit table. The target cannot be used: set it again.',
    );
    setLocale('de');
    expect(fitsLabel(flag)).toBe('Standardpassungen');
    expect(fitsDetail(flag, LID, PETG)).toBe(
      'Löcher für Einschmelzmuttern nutzen die nicht kalibrierte Passungstabelle für PETG. Drucken Sie den Prüfkörper, um Ihren Drucker zu vermessen.',
    );
  });

  it('flags the features whose value the calibration has not measured yet, and offers that piece of the coupon', () => {
    const pegOnly: FitTableView = { ...CALIBRATED, hole_shrink_mm: 0.05, not_measured: { hole_shrink: 'peg_room' } };
    const made: MadeFor = { ...PETG, target: { ...PETG.target!, calibrated: true } };
    // The pin's hole takes the sliding clearance, which the peg measured.
    const both = part('lid', [...LID.features, feature('pegs', 'pin', { end: 'hole', diameter_mm: 4, at: [CORNERS[0]!] })], made);
    const kept: Library = { calibrated: new Map([['bambu-lab-p1s petg', pegOnly]]), materials: MATERIALS };
    const model = { ...project(both), pins: { [PETG.name]: pegOnly } };
    const flag = mockFitFlag(both, model, kept)!;
    expect(flag).toMatchObject({ features: ['inserts'], open: ['hole_shrink'], fit_source: 'estimated:bambu-lab-p1s/petg', calibrated: false, ready: [] });
    expect(fitsLabel(flag)).toBe('Fit not measured yet');
    expect(fitsStep(flag, made)).toBe('rest');
    expect(openCalibrationOf(flag)).toEqual({ printer: 'bambu-lab-p1s', material: 'petg', piece: 'steel' });
    expect(fitsDetail(flag, both, made)).toBe(
      'Heat-insert holes need a value that your PETG calibration has not measured yet. Try a steel pin in the holes of the coupon to measure it.',
    );
    // With the steel pin's row in the library the part moves to it, with all its fits.
    const full: Library = { ...kept, calibrated: new Map([['bambu-lab-p1s petg', CALIBRATED]]) };
    const ready = mockFitFlag(both, model, full)!;
    expect(ready).toMatchObject({ features: ['inserts', 'pegs'], open: ['hole_shrink'], ready: [PETG.name] });
    expect(fitsLabel(ready)).toBe('Different calibration');
    expect(fitsStep(ready, made)).toBe('apply');
    expect(fitsDetail(ready, both, made)).toBe(
      'Heat-insert holes and pin hole use another PETG calibration than the one in Settings. You can move to the one in Settings.',
    );
    // The project does not go back to a calibration that measured less.
    expect(mockFitFlag(both, { ...model, pins: { [PETG.name]: CALIBRATED } }, kept)).toBeNull();
    // The steel pin came first, so the clearances are open.
    const clearances: FitFlag = { ...flag, features: ['pegs'], open: ['sliding'] };
    expect(openCalibrationOf(clearances)?.piece).toBe('peg');
    expect(fitsDetail(clearances, both, made)).toBe(
      'Pin hole needs a value that your PETG calibration has not measured yet. Try the printed peg in the holes of the coupon to measure it.',
    );
    expect(openCalibrationOf({ ...flag, open: [] })).toBeNull();
  });

  it('lists each changed number to the micrometre', () => {
    const size = { part: 'lid', feature: 'inserts', size: 'diameter_mm', was_mm: 4.404, now_mm: 4.2 };
    expect(sizeLine(size)).toBe('Inserts in Lid: Ø 4.404 → 4.20 mm');
    expect(sizeLine({ ...size, size: 'neck_mm' })).toBe('Inserts in Lid: neck 4.404 → 4.20 mm');
    // Below the part's name, the line leaves it out.
    expect(partSizeLine(size)).toBe('Inserts: Ø 4.404 → 4.20 mm');
    // A snap-fit hook's arm follows the material (F-503).
    expect(partSizeLine({ ...size, size: 'thickness_mm' })).toBe('Inserts: arm thickness 4.404 → 4.20 mm');
    setLocale('de');
    expect(sizeLine(size)).toBe('Inserts in Lid: Ø 4,404 → 4,20 mm');
  });
});

describe('fit feedback in words (F-904)', () => {
  afterEach(() => setLocale('en'));

  it('says that a table was corrected from prints, and that the coupon measures the rest', () => {
    const flag: FitFlag = {
      features: ['inserts'],
      fit_source: 'corrected:bambu-lab-p1s/petg',
      material: 'PETG',
      calibrated: false,
      open: [],
      ready: [],
      ready_corrected: false,
    };
    expect(fitsLabel(flag)).toBe('Corrected fits');
    expect(fitsDetail(flag, LID, PETG)).toBe(
      'Heat-insert holes use the PETG fit table that your prints corrected. Print the fit coupon to measure its other values too.',
    );
    // An undo took the project back to the default; the library still has the table.
    const back = { ...flag, fit_source: 'default:bambu-lab-p1s/petg', ready: [PETG.name], ready_corrected: true };
    expect(fitsLabel(back)).toBe('Default fits');
    expect(fitsDetail(back, LID, PETG)).toMatch(/The table that your prints corrected is ready to use\.$/);
    const sources = [back.fit_source, flag.fit_source, 'calibrated:bambu-lab-p1s/petg', 'estimated:bambu-lab-p1s/petg'];
    expect(sources.map(fitOrigin)).toEqual([
      'default',
      'corrected',
      'calibrated',
      'estimated',
    ]);
  });

  it('names a fit and the size to measure by its kind', () => {
    expect(['heat_insert', 'plain', 'pin', 'alignment_pin', 'dovetail', 'snap_fit', 'split_joint'].map(fitKind)).toEqual([
      'heat-insert hole',
      'plain hole',
      'pin hole',
      'pin hole',
      'dovetail slot',
      'snap-fit catch',
      'joint between pieces',
    ]);
    expect(['captive_nut', 'dovetail', 'snap_fit', 'bearing_seat'].map(dimension)).toEqual([
      'fits.size.nutFlats',
      'fits.size.neck',
      'fits.size.width',
      'fits.size.diameter',
    ]);
  });

  it('finds the feature a face belongs to', () => {
    // A hole's wall, a pattern's copy, and a face an edit split.
    expect(['inserts[c1].wall', 'ring[2]/seat[c].floor', 'base.side[front]'].map(featureOfFace)).toEqual(['inserts', 'ring', 'base']);
  });

  it('words a correction that was made at another size', () => {
    const vent = { feature: 'vent', made_at_mm: 5, now_mm: 8, from_table: false };
    expect(waitingDetail('lid', vent)).toBe('Vent was corrected from a print at 5.00 mm. At 8.00 mm it is drawn as designed. Print it to see how it fits.');
    expect(waitingDetail('lid', { feature: 'inserts', made_at_mm: 4, now_mm: 5.6, from_table: true })).toBe(
      "Inserts was corrected from a print at 4.00 mm. At 5.60 mm it takes the fit table's value. Print it to see how it fits.",
    );
    setLocale('de');
    expect(waitingDetail('lid', vent)).toBe('Vent wurde nach einem Druck mit 5,00 mm korrigiert. Mit 8,00 mm gilt das Maß aus dem Entwurf. Ein Druck zeigt, wie es passt.');
  });

  it('words a report and a correction', () => {
    expect(saidLine('lid', { feature: 'inserts', fit: 'too_tight', measured_mm: null })).toBe('Inserts: too tight');
    expect(saidLine('lid', { feature: 'inserts', fit: 'too_loose', measured_mm: 4.5 })).toBe('Inserts: too loose, measured 4.50 mm');
    const change = {
      feature: 'nuts',
      fit: 'too_tight' as const,
      record: 1,
      value: 'hole_shrink',
      was_per_side_mm: 0.19,
      now_per_side_mm: 0.24,
      was_mm: 5.88,
      now_mm: 5.98,
    };
    expect(featureLine('lid', change, 'captive_nut')).toBe('Nuts: nut across flats 5.88 → 5.98 mm');
    setLocale('de');
    expect(saidLine('lid', { feature: 'inserts', fit: 'too_tight', measured_mm: 3.9 })).toBe('Inserts: zu eng, gemessen 3,90 mm');
  });
});
