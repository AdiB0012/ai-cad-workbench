import { describe, expect, it } from 'vitest';
import type { Frame, MadeFor, PartSlicing, Pose, PreviewView, SlicedPart, Weight } from './core';
import type { MessageKey } from './i18n/index.svelte';
import { alsoAffected, boughtPlaced, isLaidOut, previewRows } from './preview';

/** Names the message and its values, so a test sees what the list asked for. */
const t = (key: MessageKey, params: Record<string, string | number> = {}) =>
  Object.keys(params).length === 0 ? key : `${key}(${Object.values(params).join(',')})`;

const EMPTY: PreviewView = { parameters: [], targets: [], parts: [], swings: [], sizes: [], meshes: [], skeleton: [], interfaces: [], places: [], joints: [], rules: [], blueprints: null, traces: null, plates: [], checks: [], slicing: [], balance: null };

function weight(mass_g: number, material = 'PETG'): Weight {
  return {
    volume_mm3: 9600,
    mass_g,
    centre_of_mass_mm: [30, 20, 2],
    inertia_g_mm2: [1, 2, 3, 0, 0, 0],
    material,
    material_source: `default:${material.toLowerCase()}`,
    density_g_per_cm3: 1.24,
    wall_count: 2,
    line_width_mm: 0.42,
    infill_pct: 15,
    accuracy_pct: 15,
  };
}

function madeFor(material: string, own = false): MadeFor {
  return {
    name: `p1s_${material.toLowerCase()}`,
    own,
    target: {
      printer: { id: 'bambu-lab-p1s', name: 'P1S' },
      nozzle_mm: 0.4,
      nozzle_material: 'stainless_steel',
      plate: { id: 'textured_pei', name: 'Textured PEI' },
      material: { id: material.toLowerCase(), name: material },
      calibrated: false,
    },
    error: null,
    kept: null,
  };
}

describe('the preview list (F-205)', () => {
  it('lists each parameter with its value before and after, and new and removed ones', () => {
    const rows = previewRows(
      {
        ...EMPTY,
        parameters: [
          { name: 'base_t', before: { expression: '4 mm', value: '4.00 mm' }, after: { expression: '7 mm', value: '7.00 mm' } },
          // The same value written another way shows what was written.
          { name: 'gap', before: { expression: '1 mm', value: '1.00 mm' }, after: { expression: '0.5 mm * 2', value: '1.00 mm' } },
          { name: 'rib_t', before: null, after: { expression: 'base_t / 2', value: '3.50 mm' } },
          { name: 'old', before: { expression: 'nope + 1', value: null }, after: null },
        ],
      },
      t,
    );
    expect(rows).toEqual([
      { label: 'base_t', before: '4.00 mm', after: '7.00 mm', note: null },
      { label: 'gap', before: '1 mm', after: '0.5 mm * 2', note: null },
      { label: 'rib_t', before: null, after: '3.50 mm', note: 'preview.new' },
      { label: 'old', before: 'nope + 1', after: null, note: 'preview.removed' },
    ]);
  });

  it('lists what the project and a part are made for, before and after (F-800)', () => {
    const line = (material: string) => `P1S · target.nozzle(0.4) · ${material} · Textured PEI`;
    const rows = previewRows(
      {
        ...EMPTY,
        targets: [
          { part: null, before: madeFor('PLA'), after: madeFor('PETG') },
          { part: 'tyre', before: null, after: madeFor('TPU', true) },
          { part: 'lid', before: madeFor('PLA'), after: madeFor('PLA', true) },
          { part: 'wing', before: madeFor('PLA', true), after: madeFor('PLA') },
          { part: 'nose', before: madeFor('PLA', true), after: madeFor('PLA', true) },
        ],
      },
      t,
    );
    expect(rows).toEqual([
      { label: 'target.madeFor', before: line('PLA'), after: line('PETG'), note: null },
      { label: 'target.madeForOf(Tyre)', before: null, after: line('TPU'), note: null },
      { label: 'target.madeForOf(Lid)', before: null, after: line('PLA'), note: 'target.own' },
      { label: 'target.madeForOf(Wing)', before: null, after: line('PLA'), note: 'preview.targetDefault' },
      { label: 'target.madeForOf(Nose)', before: null, after: line('PLA'), note: 'preview.targetValues' },
    ]);
  });

  it('says that a part is bought from now on, or printed again and for what (F-404)', () => {
    const rows = previewRows(
      {
        ...EMPTY,
        targets: [
          { part: 'rod', before: madeFor('PLA'), after: madeFor('PLA'), bought: true },
          { part: 'nose', before: madeFor('PLA'), after: madeFor('PLA'), bought: false },
        ],
      },
      t,
    );
    expect(rows).toEqual([
      { label: 'Rod', before: null, after: 'part.buy', note: null },
      { label: 'target.madeForOf(Nose)', before: 'part.buy', after: 'P1S · target.nozzle(0.4) · PLA · Textured PEI', note: null },
    ]);
  });

  it('says how a part lay on the plate before and after (F-506)', () => {
    const fields = [
      { field: 'orientation.lies', before: '+Z', after: 'wing.end' },
      { field: 'orientation.load', before: 'auto', after: 'Y' },
    ];
    const rows = previewRows({ ...EMPTY, parts: [{ part: 'wing', name: 'Wing', change: 'changed', fields, features: [], before: null, after: null }] }, t);
    expect(rows).toEqual([
      { label: 'preview.lies(Wing)', before: 'as modeled', after: 'on wing.end', note: null },
      { label: 'preview.load(Wing)', before: 'Along its long side', after: 'Along Y', note: null },
    ]);
  });

  it('says what a part and a feature were called, and that nothing else about them changed (D-03)', () => {
    const called = (before: string, after: string) => [{ field: 'name', before, after }];
    const seat = { id: 'holes', name: 'Bearing seat', kind: 'hole', change: 'changed' as const, moved: false, fields: called('Holes', 'Bearing seat') };
    const box = { size_mm: [60, 40, 4] as [number, number, number], min_mm: [0, 0, 0] as [number, number, number], volume_mm3: 9600, weight: null };
    const part = { part: 'mount', name: 'Mount', change: 'changed' as const, fields: called('Mount', 'Motorhalter'), features: [seat], before: box, after: box };
    expect(previewRows({ ...EMPTY, parts: [part] }, t)).toEqual([
      { label: 'preview.name(Mount)', before: 'Mount', after: 'Motorhalter', note: null },
      { label: 'preview.name(Mount · Holes)', before: 'Holes', after: 'Bearing seat', note: null },
    ]);
  });

  it('shows only the sizes that change, axis by axis, and the volume to 0.01 cm³', () => {
    const rows = previewRows(
      {
        ...EMPTY,
        parts: [
          {
            part: 'plate',
            name: 'Plate',
            change: 'changed',
            fields: [],
            features: [],
            before: { size_mm: [60, 40, 4], min_mm: [0, 0, 0] as [number, number, number], volume_mm3: 9600, weight: null },
            after: { size_mm: [60, 40.001, 7], min_mm: [0, 0, 0] as [number, number, number], volume_mm3: 16800, weight: null },
          },
          // The volume alone changes: a hole.
          {
            part: 'gear',
            name: 'Gear',
            change: 'changed',
            fields: [],
            features: [],
            before: { size_mm: [40, 40, 8], min_mm: [0, 0, 0] as [number, number, number], volume_mm3: 10000, weight: null },
            after: { size_mm: [40, 40, 8], min_mm: [0, 0, 0] as [number, number, number], volume_mm3: 9900, weight: null },
          },
        ],
      },
      t,
    );
    expect(rows).toEqual([
      { label: 'preview.sizeAlong(Plate,Z)', before: 'preview.mm(4.00)', after: 'preview.mm(7.00)', note: null },
      { label: 'preview.volume(Plate)', before: 'preview.cm3(9.60)', after: 'preview.cm3(16.80)', note: null },
      { label: 'preview.volume(Gear)', before: 'preview.cm3(10.00)', after: 'preview.cm3(9.90)', note: null },
    ]);
  });

  it('says what the change adds to the print, once the slicer worked out both sides (F-510)', () => {
    const box = { size_mm: [60, 40, 4] as [number, number, number], min_mm: [0, 0, 0] as [number, number, number], volume_mm3: 9600, weight: null };
    const part = { part: 'mount', name: 'Mount', change: 'changed' as const, fields: [], features: [], before: box, after: box };
    const waits: PartSlicing = { part: 'mount', supports: false, sliced: null, not_sliced: null };
    const takes = (time_s: number, grams: number, also: Partial<SlicedPart> = {}): PartSlicing => ({
      ...waits,
      sliced: {
        time_s,
        grams,
        support_grams: 0,
        support_cm3: 0,
        profile: { slicer: 'orcaslicer', printer: 'P1S', process: 'Standard', filament: 'PLA', layer_height_mm: 0.2, adjusted: false, support_angle_deg: null },
        cost: null,
        ...also,
      },
    });
    const rows = (before: PartSlicing[], after: PartSlicing[], was: typeof part | null = part) =>
      previewRows({ ...EMPTY, parts: [{ ...part, change: was ? 'changed' : 'added', before: was ? box : null }], slicing: after }, t, before).filter(({ label }) =>
        /^preview\.(printTime|filament|support|cost)/.test(label),
      );
    const time = 'preview.printTimeIn(Mount,OrcaSlicer)';

    expect(rows([takes(1145, 6)], [takes(1188, 7.2)])).toEqual([
      { label: time, before: '19 min 5 s', after: '19 min 48 s', note: '+43 s' },
      { label: 'preview.filament(Mount)', before: '6.0 g', after: '7.2 g', note: '+1.2 g' },
    ]);
    // Support that comes, and a thinner wall that costs less.
    expect(
      rows(
        [takes(1200, 8, { cost: { amount: 0.16, currency: 'EUR' } })],
        [takes(1140, 7, { support_grams: 1.5, support_cm3: 1.2, cost: { amount: 0.14, currency: 'EUR' } })],
      ),
    ).toEqual([
      { label: time, before: '20 min', after: '19 min', note: '−1 min' },
      { label: 'preview.filament(Mount)', before: '8.0 g', after: '7.0 g', note: '−1.0 g' },
      { label: 'preview.support(Mount)', before: '0.0 g', after: '1.5 g', note: '+1.5 g' },
      { label: 'preview.cost(Mount)', before: '€0.16', after: '€0.14', note: '−€0.02' },
    ]);
    // A new part has no before, and support it takes none of is no line.
    expect(rows([], [takes(1188, 7.2)], null)).toEqual([
      { label: time, before: null, after: '19 min 48 s', note: null },
      { label: 'preview.filament(Mount)', before: null, after: '7.2 g', note: null },
    ]);
    // Until both are there the list says so, and a slicer that failed now says why.
    const waiting = [{ label: 'preview.printTime(Mount)', before: null, after: null, note: 'preview.slicing' }];
    expect(rows([takes(1188, 7.2)], [waits])).toEqual(waiting);
    expect(rows([waits], [takes(1188, 7.2)])).toEqual(waiting);
    const failed: PartSlicing = { ...waits, not_sliced: { code: 'failed', slicer: 'OrcaSlicer', detail: null } };
    expect(rows([takes(1188, 7.2)], [failed])).toEqual([
      { label: 'preview.printTime(Mount)', before: null, after: null, note: 'No print time: OrcaSlicer could not slice the part.' },
    ]);
    // No slicer ran, before or after: nothing to say here.
    expect(rows([failed], [failed])).toEqual([]);
    expect(rows([takes(1188, 7.2)], [])).toEqual([]);
    // A step over the last digit that shows is no "+0.0 g" (ACW-270).
    expect(rows([takes(1188, 3.94)], [takes(1188, 3.96)])).toEqual([{ label: 'preview.filament(Mount)', before: '3.9 g', after: '4.0 g', note: null }]);
    // Nothing that shows changed.
    expect(rows([takes(1188, 7.2)], [takes(1188.2, 7.21)])).toEqual([]);
  });

  it('names a loft that swings out first, with its profiles and what helps (F-101)', () => {
    const swings = [{ part: 'can', feature: 'body', stray_mm: 1.734, between: ['s2', 's3'] as [string, string] }];
    const parameters = [{ name: 'gap', before: null, after: { expression: '1 mm', value: '1.00 mm' } }];
    expect(previewRows({ ...EMPTY, swings, parameters }, t)).toEqual([
      { label: 'preview.swing(Can · Body,S2,S3)', before: null, after: 'preview.mm(1.73)', note: 'preview.swingHelp', warning: true },
      { label: 'gap', before: null, after: '1.00 mm', note: 'preview.new' },
    ]);
  });

  it('words each kind of feature change, and a list that changed as changed', () => {
    const rows = previewRows(
      {
        ...EMPTY,
        parts: [
          {
            part: 'plate',
            name: 'Plate',
            change: 'changed',
            fields: [{ field: 'aliases.top', before: null, after: 'body.end' }],
            features: [
              {
                id: 'body',
                name: 'Body',
                kind: 'extrude',
                change: 'changed',
                moved: false,
                fields: [
                  { field: 'distance_mm', before: 4, after: { expr: 'base_t' } },
                  { field: 'linear.count', before: 3, after: 4 },
                  { field: 'angle_deg', before: 0, after: 90 },
                ],
              },
              {
                id: 'outline',
                name: 'Outline',
                kind: 'sketch',
                change: 'changed',
                moved: true,
                fields: [
                  { field: 'suppressed', before: false, after: true },
                  { field: 'entities', before: [{ id: 'a' }], after: [{ id: 'b' }] },
                ],
              },
              { id: 'bore', name: 'Bore', kind: 'hole', change: 'added', moved: false, fields: [] },
              { id: 'round', name: 'Round', kind: 'fillet', change: 'removed', moved: false, fields: [] },
            ],
            before: null,
            after: null,
          },
        ],
      },
      t,
    );
    expect(rows).toEqual([
      { label: 'Plate: aliases.top', before: null, after: 'body.end', note: 'preview.new' },
      { label: 'Plate · Body: distance_mm', before: 'preview.mm(4.00)', after: 'base_t', note: null },
      { label: 'Plate · Body: linear.count', before: '3', after: '4', note: null },
      { label: 'Plate · Body: angle_deg', before: 'preview.deg(0.00)', after: 'preview.deg(90.00)', note: null },
      { label: 'Plate · Outline', before: null, after: null, note: 'preview.moved' },
      { label: 'Plate · Outline', before: 'preview.active', after: 'preview.suppressed', note: null },
      { label: 'Plate · Outline: entities', before: null, after: null, note: 'preview.changed' },
      { label: 'Plate · Bore', before: null, after: 'hole', note: 'preview.new' },
      { label: 'Plate · Round', before: 'fillet', after: null, note: 'preview.removed' },
    ]);
  });

  it('says whose mirror image a part is and what its texts say, and that it goes its own way (F-101)', () => {
    const rowsOf = (fields: { field: string; before: string | null; after: string | null }[], change: 'added' | 'changed' = 'changed') =>
      previewRows({ ...EMPTY, parts: [{ part: 'pod_right', name: 'Pod right', change, fields, features: [], before: null, after: null }] }, t);
    const of = 'preview.mirrorOf(Pod right)';
    const label = 'preview.mirrorText(Pod right,Label)';
    // The plane follows from the place, which has a row of its own.
    const made = [{ field: 'mirrored.of', before: null, after: 'pod_left' }, { field: 'mirrored.plane', before: null, after: 'XZ' }, { field: 'mirrored.texts.label', before: null, after: 'R' }];
    expect(rowsOf(made, 'added').slice(1)).toEqual([{ label: of, before: null, after: 'Pod left', note: null }, { label, before: null, after: 'R', note: null }]);
    expect(rowsOf([{ field: 'mirrored.texts.label', before: 'R', after: 'R2' }])).toEqual([{ label, before: 'R', after: 'R2', note: null }]);
    const freed = made.map(({ field, after }) => ({ field, before: after, after: null }));
    expect(rowsOf(freed)).toEqual([{ label: of, before: 'Pod left', after: null, note: 'preview.ownWay' }]);
  });

  it('says where a part is cut and whose piece one is (F-803)', () => {
    const rowsOf = (part: string, fields: { field: string; before: string | number | null; after: string | number | null }[]) =>
      previewRows({ ...EMPTY, parts: [{ part, name: part, change: 'changed', fields, features: [], before: null, after: null }] }, t);
    expect(rowsOf('floor', [{ field: 'split.c1', before: 'X 200 mm', after: 'X 243 mm' }, { field: 'split.c2', before: 'Y 90 mm', after: null }])).toEqual([
      { label: 'preview.cut(Floor,c1)', before: 'X 200 mm', after: 'X 243 mm', note: null },
      { label: 'preview.cut(Floor,c2)', before: 'Y 90 mm', after: null, note: null },
    ]);
    expect(rowsOf('floor_1', [{ field: 'piece.number', before: null, after: 1 }, { field: 'piece.of', before: null, after: 'floor' }])).toEqual([
      { label: 'preview.pieceOf(Floor 1)', before: null, after: 'Floor', note: null },
    ]);
  });

  it('names a new part with its whole size, and a removed part alone', () => {
    const rows = previewRows(
      {
        ...EMPTY,
        parts: [
          {
            part: 'cover',
            name: 'Cover',
            change: 'added',
            fields: [],
            features: [{ id: 'lid', name: 'Lid', kind: 'extrude', change: 'added', moved: false, fields: [] }],
            before: null,
            after: { size_mm: [20, 10, 2], min_mm: [0, 0, 0] as [number, number, number], volume_mm3: 400, weight: null },
          },
          {
            part: 'old',
            name: 'Old',
            change: 'removed',
            fields: [],
            features: [],
            before: { size_mm: [1, 1, 1], min_mm: [0, 0, 0] as [number, number, number], volume_mm3: 1, weight: null },
            after: null,
          },
        ],
      },
      t,
    );
    expect(rows).toEqual([
      { label: 'Cover', before: null, after: null, note: 'preview.newPart' },
      { label: 'preview.size(Cover)', before: null, after: 'preview.box(20.00,10.00,2.00)', note: null },
      { label: 'preview.volume(Cover)', before: null, after: 'preview.cm3(0.40)', note: null },
      { label: 'Cover · Lid', before: null, after: 'extrude', note: 'preview.new' },
      { label: 'Old', before: null, after: null, note: 'preview.removedPart' },
    ]);
  });
  it('shows the estimated mass where it changes to 0.1 g, with the material (F-600)', () => {
    const box = { size_mm: [60, 40, 4] as [number, number, number], min_mm: [0, 0, 0] as [number, number, number], volume_mm3: 9600 };
    const rows = previewRows(
      {
        ...EMPTY,
        parts: [
          { part: 'plate', name: 'Plate', change: 'changed', fields: [], features: [], before: { ...box, weight: weight(18.43) }, after: { ...box, weight: weight(24.1) } },
          // Less than 0.05 g apart: no row.
          { part: 'gear', name: 'Gear', change: 'changed', fields: [], features: [], before: { ...box, weight: weight(5.01) }, after: { ...box, weight: weight(5.04) } },
          // Another material: each value names its own.
          { part: 'lid', name: 'Lid', change: 'changed', fields: [], features: [], before: { ...box, weight: weight(10, 'PLA') }, after: { ...box, weight: weight(10.2) } },
          // No target before, a new part: the mass after alone.
          { part: 'clip', name: 'Clip', change: 'changed', fields: [], features: [], before: { ...box, weight: null }, after: { ...box, weight: weight(1) } },
          // No mass after, as without a target: no row.
          { part: 'tag', name: 'Tag', change: 'changed', fields: [], features: [], before: { ...box, weight: weight(1) }, after: { ...box, weight: null } },
        ],
      },
      t,
    );
    expect(rows).toEqual([
      { label: 'preview.mass(Plate,PETG)', before: 'preview.g(18.4)', after: 'preview.g(24.1)', note: null },
      { label: 'preview.massOnly(Lid)', before: 'preview.gOf(10.0,PLA)', after: 'preview.gOf(10.2,PETG)', note: null },
      { label: 'preview.mass(Clip,PETG)', before: null, after: 'preview.g(1.0)', note: null },
    ]);
  });

  it('shows where the skeleton and the places go (F-111, F-117, F-119)', () => {
    const at = (x: number) => ({ rotation: [[1, 0, 0], [0, 1, 0], [0, 0, 1]], move_mm: [x, 0, -0.001] }) as Pose;
    const axle = (x: number): Frame => ({ kind: 'axis', point: [x, 0, 30], direction: [0, 1, 0] });
    const place = { place: 'wheel_fl', part: 'wheel', fields: [], moves: false, before: null, after: null };
    const rows = previewRows(
      {
        ...EMPTY,
        skeleton: [
          { name: 'axle', change: 'changed', fields: [], before: axle(215), after: axle(230) },
          { name: 'floor', change: 'added', fields: [], before: null, after: { kind: 'plane', point: [0, 0, 5], direction: [0, 0, 1] } },
          { name: 'old', change: 'removed', fields: [], before: axle(1), after: null },
          { name: 'beam', change: 'changed', fields: [{ field: 'axis.axis', before: 'Y', after: 'X' }], before: axle(1), after: axle(1) },
        ],
        places: [
          { ...place, change: 'changed', moves: true, before: at(215), after: at(230) },
          { ...place, place: 'nose', change: 'added', after: at(4) },
          { ...place, place: 'spare', change: 'removed', before: at(4) },
          // Turned on the spot, and written otherwise without a move.
          { ...place, place: 'wing', change: 'changed', moves: true, before: at(4), after: at(4) },
          { ...place, place: 'pod', change: 'changed', fields: [{ field: 'flip', before: null, after: true }], before: at(4), after: at(4) },
          // It waits for its part, so it is nowhere yet.
          { ...place, place: 'duct', change: 'added' },
        ],
      },
      t,
    );
    expect(rows).toEqual([
      { label: 'preview.skeleton(axle)', before: 'preview.point(215.00,0.00,30.00)', after: 'preview.point(230.00,0.00,30.00)', note: null },
      { label: 'preview.skeleton(floor)', before: null, after: 'preview.point(0.00,0.00,5.00)', note: 'preview.new' },
      { label: 'preview.skeleton(old)', before: 'preview.point(1.00,0.00,30.00)', after: null, note: 'preview.removed' },
      { label: 'preview.skeleton(beam): axis.axis', before: 'Y', after: 'X', note: null },
      { label: 'preview.place(wheel_fl)', before: 'preview.point(215.00,0.00,0.00)', after: 'preview.point(230.00,0.00,0.00)', note: null },
      { label: 'preview.place(nose)', before: null, after: 'preview.point(4.00,0.00,0.00)', note: 'preview.new' },
      { label: 'preview.place(spare)', before: 'preview.point(4.00,0.00,0.00)', after: null, note: 'preview.removed' },
      { label: 'preview.place(wing)', before: null, after: null, note: 'preview.turned' },
      { label: 'preview.place(pod): flip', before: null, after: null, note: 'preview.changed' },
      { label: 'preview.place(duct)', before: null, after: null, note: 'preview.new' },
    ]);
  });
});

describe('what a change does to other parts (F-118, F-119)', () => {
  const NOWHERE: Pose = { rotation: [[1, 0, 0], [0, 1, 0], [0, 0, 1]], move_mm: [0, 0, 0] };
  const part = (id: string, features: PreviewView['parts'][number]['features'] = []): PreviewView['parts'][number] => ({
    part: id,
    name: id,
    change: 'changed',
    fields: [],
    features,
    before: null,
    after: null,
  });
  const mesh = (id: string): PreviewView['meshes'][number] => ({ part: id, state: 'ready', bodies: [], error: null });
  const place = (name: string, of: string, moves = true): PreviewView['places'][number] => ({
    place: name,
    part: of,
    change: 'changed',
    fields: [],
    moves,
    before: NOWHERE,
    after: { ...NOWHERE, move_mm: [5, 0, 0] },
  });

  it('names each part that rebuilds or moves and is not written itself', () => {
    const own = part('mount', [{ id: 'base', name: 'Base', kind: 'extrude', change: 'changed', moved: false, fields: [{ field: 'distance_mm', before: 4, after: 5 }] }]);
    const preview: PreviewView = {
      ...EMPTY,
      // A new material weighs another part again, and builds none (F-600).
      parts: [part('chassis'), own, part('cover')],
      meshes: [mesh('chassis'), mesh('mount')],
      places: [place('mount', 'mount'), place('wheel_fl', 'wheel'), place('wheel_fr', 'wheel'), place('nose', 'nose', false)],
    };
    expect(alsoAffected(preview)).toEqual({ parts: ['chassis', 'wheel'], reshaped: ['chassis'], moved: 'Wheel (wheel_fl, wheel_fr)' });
  });

  it('says nothing for a change that stays in its part', () => {
    const own = part('mount', [{ id: 'base', name: 'Base', kind: 'extrude', change: 'added', moved: false, fields: [] }]);
    expect(alsoAffected({ ...EMPTY, parts: [own], meshes: [mesh('mount')] })).toBeNull();
    expect(alsoAffected(EMPTY)).toBeNull();
    // A fix of the mount that sets a parameter: the card says already whose it is.
    const thicker: PreviewView = { ...EMPTY, parts: [part('mount'), part('lid')], meshes: [mesh('mount'), mesh('lid')] };
    expect(alsoAffected(thicker, 'mount')?.parts).toEqual(['lid']);
    expect(alsoAffected(thicker)?.parts).toEqual(['mount', 'lid']);
  });

  it('shows one hole of an interface by where it lay and lies', () => {
    const interfaces: PreviewView['interfaces'] = [
      {
        name: 'deck_mount',
        change: 'changed',
        fields: [
          { field: 'holes.a', before: [-15, 10], after: [-15, { expr: 'gap' }] },
          { field: 'holes.e', before: null, after: [0, 0] },
          { field: 'at_mm', before: null, after: [{ expr: 'wheelbase / 2' }, 0] },
          { field: 'turn_deg', before: null, after: 90 },
          { field: 'toward_deg.a', before: 90, after: 180 },
        ],
      },
      { name: 'tail', change: 'removed', fields: [] },
    ];
    expect(previewRows({ ...EMPTY, interfaces }, t)).toEqual([
      { label: 'preview.interfaceHole(deck_mount,a)', before: '-15, 10', after: '-15, gap', note: null },
      { label: 'preview.interfaceHole(deck_mount,e)', before: null, after: '0, 0', note: 'preview.new' },
      { label: 'preview.interfaceMiddle(deck_mount)', before: '0, 0', after: 'wheelbase / 2, 0', note: null },
      { label: 'preview.interface(deck_mount): turn_deg', before: null, after: 'preview.deg(90.00)', note: 'preview.new' },
      { label: 'preview.interfaceWay(deck_mount,a)', before: 'preview.deg(90.00)', after: 'preview.deg(180.00)', note: null },
      { label: 'preview.interface(tail)', before: null, after: null, note: 'preview.removed' },
    ]);
  });
});

it('a joint that turns without its range goes all the way round, and one of another kind only loses its range (F-111)', () => {
  const joint = (kind: 'revolute' | 'slider', fields: PreviewView['joints'][number]['fields']) => ({ ...EMPTY, joints: [{ joint: 'steer', kind, moves: 'upright', change: 'changed' as const, fields }] });
  const range = { label: 'preview.jointRange(steer)' };
  expect(previewRows(joint('revolute', [{ field: 'range_deg', before: [-30, 30], after: null }]), t)).toMatchObject([{ ...range, after: null, note: 'moving.free' }]);
  const turned = previewRows(joint('revolute', [
    { field: 'kind', before: 'slider', after: 'revolute' },
    { field: 'range_deg', before: null, after: [-30, 30] },
    { field: 'range_mm', before: [0, 10], after: null },
  ]), t);
  expect(turned).toMatchObject([{ note: null }, { ...range, before: null, note: null }, { ...range, after: null, note: 'preview.removed' }]);
});

it('a rule of the layout that goes shows why, and one that comes back says so (F-413)', () => {
  const rules = [
    { rule: 'battery', text: 'The battery lies on the centre line.', why: 'Two packs' },
    { rule: 'width', text: 'The wheels stay within the width.', why: null },
  ];
  expect(previewRows({ ...EMPTY, rules }, t)).toEqual([
    { label: 'preview.rule(The battery lies on the centre line.)', before: null, after: null, note: 'preview.ruleLeft(Two packs)', warning: true },
    { label: 'preview.rule(The wheels stay within the width.)', before: null, after: null, note: 'preview.ruleKept' },
  ]);
});

describe('where a change is looked at (F-111, F-205)', () => {
  const pose: Pose = { rotation: [[1, 0, 0], [0, 1, 0], [0, 0, 1]], move_mm: [0, 0, 0] };
  const place = (part: string, change: 'added' | 'changed') => ({ place: part, part, change, fields: [], moves: true, before: change === 'added' ? null : pose, after: pose });
  const part = { part: 'floor', name: 'Floor', change: 'added' as const, fields: [], features: [], before: null, after: null };

  it('knows the bought parts that come to a place of their own (F-404)', () => {
    const made = (kind: string, id = kind) => ({ id, name: id, kind, change: 'added' as const, moved: false, fields: [] });
    const motor = { ...part, part: 'motor', features: [made('component')] };
    const mount = { ...part, features: [made('sketch'), made('extrude'), made('component')] };
    const change = { ...EMPTY, parts: [motor, mount, { ...motor, part: 'spare' }], places: [place('motor', 'added'), place('floor', 'added')] };
    expect(boughtPlaced(change)).toEqual(['motor']);
    expect(boughtPlaced({ ...change, places: [place('motor', 'changed')] })).toEqual([]);
  });

  it('is where the parts stand when it touches the layout alone, or places several', () => {
    expect(isLaidOut(EMPTY)).toBe(false);
    expect(isLaidOut({ ...EMPTY, places: [place('floor', 'changed')] })).toBe(true);
    expect(isLaidOut({ ...EMPTY, parts: [part], places: [place('floor', 'added'), place('motor', 'added')] })).toBe(true);
  });

  it('is the part as modeled when one part is new or altered, whatever moves with it', () => {
    expect(isLaidOut({ ...EMPTY, parts: [part] })).toBe(false);
    expect(isLaidOut({ ...EMPTY, parts: [part], places: [place('floor', 'added')] })).toBe(false);
    expect(isLaidOut({ ...EMPTY, parts: [part], places: [place('floor', 'changed'), place('motor', 'changed')] })).toBe(false);
  });
});
