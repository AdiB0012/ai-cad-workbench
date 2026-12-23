import { afterEach, describe, expect, it } from 'vitest';
import type { FeatureView, FitFlag, FitTableView, MadeFor, PartView } from './core';
import { mockApplyCalibration, mockFitFlag, takesFits, type Library } from './core/mock-calibration';
import { MOCK_MODELED } from './core/mock-lifecycle';
import { appliedLines, fitsDetail, fitsLabel, sizeLine } from './fits';
import { setLocale } from './i18n/index.svelte';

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
  return { id, kind, suppressed, inputs: { id, ...inputs }, settable: true, intent: null };
}

const CORNERS = [
  { id: 'c1', at_mm: [-24, -14] },
  { id: 'c2', at_mm: [24, -14] },
];

function part(id: string, features: FeatureView[], made_for: MadeFor | null = PETG): PartView {
  return { id, made_for, lifecycle: MOCK_MODELED, aliases: {}, features, prints: [], weight: null };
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
  default_of: null,
  press_mm: 0.1,
  sliding_mm: 0.25,
  loose_mm: 0.4,
  hole_shrink_mm: 0.186,
  sources: [],
  unreadable: null,
};
const CALIBRATED: FitTableView = { ...TABLE, calibrated: true, press_mm: 0.05, sliding_mm: 0.15, hole_shrink_mm: 0.1 };
const LIBRARY: Library = new Map([['bambu-lab-p1s petg', CALIBRATED]]);
const defaultOf = () => TABLE;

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
  });

  it('flags a part until it pins the newest calibration', () => {
    expect(mockFitFlag(LID, new Map(), {})).toEqual({
      features: ['inserts'],
      fit_source: 'default:bambu-lab-p1s/petg',
      calibrated: false,
      newer: null,
    });
    expect(mockFitFlag(LID, LIBRARY, {})?.newer).toBe('calibrated:bambu-lab-p1s/petg');
    // A part with no fit-table number, or with no target, is never flagged.
    expect(mockFitFlag(part('cover', [feature('h', 'hole', { kind: 'plain', diameter_mm: 3.4 })]), LIBRARY, {})).toBeNull();
    expect(mockFitFlag(part('loose', LID.features, null), LIBRARY, {})).toBeNull();

    const moved = mockApplyCalibration({}, { parts: [LID], made_for: PETG }, LIBRARY, defaultOf);
    if ('why' in moved) throw new Error(moved.why);
    const [lid] = moved.model.parts;
    expect(mockFitFlag(lid!, LIBRARY, moved.model.pins ?? {})).toBeNull();
    // A newer calibration flags it again.
    const newer: Library = new Map([['bambu-lab-p1s petg', { ...CALIBRATED, hole_shrink_mm: 0.15 }]]);
    expect(mockFitFlag(lid!, newer, moved.model.pins ?? {})).toMatchObject({ calibrated: true, newer: 'calibrated:bambu-lab-p1s/petg' });
  });

  it('moves only the fit table, lists each size it changes, and refuses when nothing is newer', () => {
    const moved = mockApplyCalibration({}, { parts: [LID], made_for: PETG }, LIBRARY, defaultOf);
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

    expect(mockApplyCalibration({}, { parts: [LID], made_for: PETG }, new Map(), defaultOf)).toEqual({
      field: 'targets',
      why: 'no target of the project has a newer calibration in the library: calibrate its printer and material first (Settings, Printers and calibration)',
    });
    expect(mockApplyCalibration({ targets: ['other'] }, { parts: [LID], made_for: PETG }, LIBRARY, defaultOf)).toMatchObject({
      field: 'targets',
    });
  });

  it('words the flag by what the features are, and what the user can do next', () => {
    const flag: FitFlag = { features: ['inserts'], fit_source: 'default:bambu-lab-p1s/petg', calibrated: false, newer: null };
    expect(fitsLabel(flag)).toBe('Default fits');
    expect(fitsDetail(flag, LID, 'PETG')).toBe(
      'Heat-insert holes use the uncalibrated PETG fit table. Print the fit coupon to measure your printer.',
    );
    const one = part('lid', [feature('seat', 'hole', { kind: 'bearing_seat', size: '608', at: [CORNERS[0]!] })]);
    expect(fitsDetail({ ...flag, features: ['seat'], newer: 'calibrated:bambu-lab-p1s/petg' }, one, 'PETG')).toBe(
      'Bearing seat uses the uncalibrated PETG fit table. Your calibration is ready to use.',
    );
    const older = { ...flag, calibrated: true, newer: 'calibrated:bambu-lab-p1s/petg' };
    expect(fitsLabel(older)).toBe('Older calibration');
    // A feature the part no longer lists goes by its id.
    expect(fitsDetail({ ...older, features: ['inserts', 'gone'] }, LID, 'PETG')).toBe(
      'Heat-insert holes and “gone” use an older calibration of PETG. A newer calibration is ready to use.',
    );
    setLocale('de');
    expect(fitsLabel(flag)).toBe('Standardpassungen');
    expect(fitsDetail(flag, LID, 'PETG')).toBe(
      'Löcher für Einschmelzmuttern nutzen die nicht kalibrierte Passungstabelle für PETG. Drucken Sie den Prüfkörper, um Ihren Drucker zu vermessen.',
    );
  });

  it('lists each changed number to the micrometre', () => {
    const size = { part: 'lid', feature: 'inserts', size: 'diameter_mm', was_mm: 4.404, now_mm: 4.2 };
    expect(sizeLine(size)).toBe('inserts in lid: Ø 4.404 → 4.20 mm');
    expect(sizeLine({ ...size, size: 'neck_mm' })).toBe('inserts in lid: neck 4.404 → 4.20 mm');
    expect(appliedLines({ targets: [], parts: ['lid'], sizes: [size] })).toEqual([
      'The project uses your calibration now. Undo brings the old sizes back.',
      'inserts in lid: Ø 4.404 → 4.20 mm',
    ]);
    expect(appliedLines({ targets: [], parts: [], sizes: [] })).toEqual(['The project uses your calibration now. No size changed.']);
    setLocale('de');
    expect(sizeLine(size)).toBe('inserts in lid: Ø 4,404 → 4,20 mm');
  });
});
