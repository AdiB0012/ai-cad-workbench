import { describe, expect, it } from 'vitest';
import byHand from '../../../tests/imported-by-hand.json';
import { MOCK_FILES, mockSheet } from '../core/mock-imports';
import type { Blueprint, BlueprintView, FeatureView, ImportsView, PartView, PickedFile, ReferenceFile } from '../core/types';
import { directionOf } from '../viewport/views';
import { facingOf, placeOf } from '../viewport/blueprints';
import {
  apartIn,
  blueprintCalls,
  importCalls,
  keepCall,
  pointIn,
  scaleHint,
  scaleIn,
  scaleIsShared,
  SHOWN_FROM,
  startBlueprint,
  startImport,
  tooNear,
  type BlueprintValues,
  type ImportTarget,
  type ImportValues,
} from './imports';

const NOTHING: ImportsView = { one_to: 1, followed: false, files: [], blueprints: [], traces: [] };
const OURS = { source: 'Drawn for this repository', license: 'Apache-2.0', may_share: true };
const { motor, wheel, sideView } = MOCK_FILES;
const picked = (file: PickedFile) => file;
const image = { ...sideView, size_px: [900, 300] as [number, number] };

const NEW: ImportTarget = { part: 'reference', made: { tool: 'create_part', input: { part: 'reference' } }, face: null };
const REASON = 'A model from a file, to design around';

function bring(typed: Partial<ImportValues>, file: PickedFile = picked(wheel), target = NEW, imports = NOTHING, parameters: string[] = []) {
  return importCalls(startImport(typed, target, [], imports, file.file, REASON), file, target, imports, parameters);
}

/** The input of `add_import` for what is typed. */
const placed = (typed: Partial<ImportValues>, target?: ImportTarget) => bring(typed, picked(motor), target)?.at(-1)?.input;

const known = (file: PickedFile, more: Partial<ReferenceFile> = {}): ReferenceFile => ({ file: file.file, name: file.name, bytes: file.bytes, size_px: file.size_px, source: null, license: null, may_share: false, missing: false, parts: [], ...more });

function lay(typed: Partial<BlueprintValues>, imports = NOTHING) {
  return blueprintCalls({ ...startBlueprint(null, image.file, imports), ...typed }, image, imports);
}

const AXLES: Partial<BlueprintValues> = { one: ['200', '220'], other: ['700', '220'], apart: '3600' };
const blueprintOf = (typed: Partial<BlueprintValues>, imports?: ImportsView) => (lay(typed, imports)?.calls.at(-1)?.input as { blueprint: Blueprint } | undefined)?.blueprint;

describe('the scale of a form', () => {
  it('is the whole project\'s as soon as something else goes by it (F-103)', () => {
    const blueprint = { file: image.file, full_size: true } as Blueprint;
    const laid = { ...NOTHING, blueprints: [{ id: 'side_view', blueprint } as BlueprintView] };
    const part = (inputs: object) => [{ features: [{ inputs }] } as unknown as PartView];
    expect(scaleIsShared(NOTHING, part({}))).toBe(false);
    expect(scaleIsShared(laid, [])).toBe(true);
    // The form of that blueprint may set it.
    expect(scaleIsShared(laid, [], 'side_view')).toBe(false);
    expect(scaleIsShared(laid, part({ full_size: true }), 'side_view')).toBe(true);
    expect(scaleIsShared({ ...NOTHING, followed: true }, [])).toBe(true);
  });
});

describe('the import form (F-700, F-709, F-103)', () => {
  it('makes the calls the core takes, one undo step for all of them', () => {
    // crates/acw-app/tests/imported_files.rs runs the same calls on the real files.
    expect(bring({ unit: 'm', full_size: true, origin: 'file' })).toEqual(byHand.wheel);
    const mount: ImportTarget = { part: 'mount', made: { tool: 'create_part', input: { part: 'mount' } }, face: null };
    expect(bring({ ...OURS, id: 'motor', intent: 'The motor this mount holds', on: 'YZ', offset_mm: '6', up: '-X', at_mm: ['0', '24'], turn_deg: '90' }, picked(motor), mount)).toEqual(byHand.motor);
  });

  it('puts a file on a picked face, with an expression where it takes one', () => {
    const target: ImportTarget = { part: 'mount', made: null, face: { face: 'plate.end' } };
    expect(startImport({}, target, [], NOTHING, motor.file, '').on).toBe('face');
    const calls = bring({ at_mm: ['reach / 2', '0'] }, picked(motor), target, NOTHING, ['reach']);
    expect(calls?.map(({ tool }) => tool)).toEqual(['keep_reference', 'add_import']);
    expect(calls?.at(-1)?.input).toMatchObject({ part: 'mount', on: { face: 'plate.end' }, at_mm: [{ expr: 'reach / 2' }, 0] });
    // The plane's offset goes with the plane.
    expect(placed({ offset_mm: '3' }, target)).not.toHaveProperty('offset_mm');
  });

  it('waits until what it needs is there', () => {
    for (const typed of [{ id: ' ' }, { intent: '' }, { at_mm: ['', '0'] as [string, string] }, { on: 'face' as const }, { full_size: true, one_to: '' }, { full_size: true, one_to: '0' }]) {
      expect(bring(typed), JSON.stringify(typed)).toBeNull();
    }
    // The scale is nothing to a file at the size of the model.
    expect(bring({ one_to: '' })).not.toBeNull();
  });

  it('asks for the unit of an STL file alone', () => {
    expect(bring({ unit: 'inch' })?.at(-1)?.input).toHaveProperty('unit', 'inch');
    expect(placed({ unit: 'inch' })).not.toHaveProperty('unit');
  });

  it('takes a free name, and what is known of the file', () => {
    const features = [{ id: 'reference_1' }, { id: 'reference_2' }] as FeatureView[];
    const imports = { ...NOTHING, one_to: 7, followed: false, files: [known(motor, OURS)] };
    const values = startImport({}, NEW, features, imports, motor.file, REASON);
    expect(values).toMatchObject({ id: 'reference_3', one_to: '7', ...OURS });
    // Nothing of it is said again, unless the user changes it.
    expect(importCalls(values, motor, NEW, imports, [])?.map(({ tool }) => tool)).toEqual(['create_part', 'add_import']);
    expect(importCalls({ ...values, license: 'MIT' }, motor, NEW, imports, [])?.map(({ tool }) => tool)).toEqual(['create_part', 'keep_reference', 'add_import']);
  });
});

describe('what is said of a file (F-709)', () => {
  it('leaves out what nobody typed, and keeps the name the file came with', () => {
    expect(keepCall(motor, { source: ' ', license: '', may_share: false }, undefined)?.input).toEqual({ file: motor.file, name: 'motor.step', bytes: 28_079, may_share: false });
    const renamed = { ...motor, name: 'motor (1).step' };
    expect(keepCall(renamed, { ...OURS, source: ' The maker ' }, known(motor))?.input).toMatchObject({ name: 'motor.step', source: 'The maker', license: 'Apache-2.0', may_share: true });
    expect(keepCall(renamed, { source: '', license: '', may_share: false }, known(motor))).toBeNull();
  });
});

describe('the blueprint form (F-700, F-704, F-103)', () => {
  it('makes the calls the core takes', () => {
    // crates/acw-app/tests/imported_files.rs runs the same calls on the real files.
    const made = lay({ ...OURS, ...AXLES, name: 'Side view', one_to: '7', offset_mm: '80', at_mm: ['0', '47'] });
    expect(made).toEqual({ calls: byHand.side_view, id: 'side_view', sized: true });
  });

  it('takes the distance in the unit it is typed in', () => {
    expect(apartIn({ apart: '3.6', unit: 'm' })).toBe(3600);
    expect(apartIn({ apart: '141,732', unit: 'inch' })).toBe(3599.9928);
    for (const apart of ['', '0', '-5', 'wide']) expect(apartIn({ apart, unit: 'mm' })).toBeNull();
  });

  it('shows the image at some size until its two points and their distance are there', () => {
    for (const typed of [{}, { ...AXLES, apart: '' }, { ...AXLES, other: ['', ''] as [string, string] }, { ...AXLES, other: ['204', '224'] as [string, string] }, { ...AXLES, other: ['901', '220'] as [string, string] }]) {
      const made = lay(typed);
      expect(made?.sized, JSON.stringify(typed)).toBe(false);
      expect(made?.calls.at(-1)?.input).toMatchObject({ blueprint: { apart_mm: 200 } });
    }
    expect(tooNear([200, 220], [204, 224])).toBe(true);
    expect(tooNear([200, 220], null)).toBe(false);
    expect(pointIn(['900', '300'], [900, 300])).toEqual([900, 300]);
  });

  it('lays the image so that it reads the right way round in the view it is of', () => {
    for (const from of SHOWN_FROM) {
      const shown: Partial<BlueprintValues>[] = [{ from }, { from, ...AXLES, full_size: false, apart: '500' }];
      for (const typed of shown) {
        const sheet = mockSheet(blueprintOf(typed)!, 1);
        // It faces the viewer of that view.
        expect(facingOf(sheet).dot(directionOf(from)), from).toBeCloseTo(1, 1);
        // And its middle is over the model's origin until it is placed.
        if (typed.apart === undefined) {
          const middle = placeOf(sheet, [450, 150]);
          expect([middle.x, middle.y].map((v) => Math.abs(Math.round(v * 1e6))), from).toEqual([0, 0]);
          expect(middle.z, from).toBeCloseTo(['top', 'bottom'].includes(from) ? 0 : 200 / 6);
        }
      }
    }
  });

  it('opens what was laid as it is, on every side and at any turn', () => {
    for (const from of SHOWN_FROM) {
      const values: Partial<BlueprintValues> = { ...AXLES, name: 'side_view', from, one_to: '7', at_mm: ['12', '-4'], offset_mm: '-30', turn_deg: '15', opacity_pct: 35, locked: false };
      const blueprint = blueprintOf(values)!;
      const laid: BlueprintView = { id: 'side_view', blueprint, sheet: mockSheet(blueprint, 7) };
      const imports: ImportsView = { one_to: 7, followed: false, files: [known(image)], blueprints: [laid], traces: [] };
      const again = startBlueprint(laid, image.file, imports);
      expect(again).toMatchObject({ ...values, unit: 'mm', full_size: true });
      expect(blueprintCalls(again, image, imports)?.calls, from).toEqual([{ tool: 'set_blueprint', input: { id: 'side_view', blueprint } }]);
    }
  });

  it('waits for a name, a place and a scale', () => {
    for (const typed of [{ name: '' }, { at_mm: ['', '0'] as [string, string] }, { offset_mm: 'far' }, { one_to: '' }]) expect(lay({ ...AXLES, ...typed }), JSON.stringify(typed)).toBeNull();
    expect(lay({ ...AXLES, full_size: false, one_to: '' })).not.toBeNull();
  });
});

describe('the scale of the project (F-103)', () => {
  it('is 1 : 0.01 to 1 : 1000', () => {
    expect([scaleIn('7'), scaleIn('0,5'), scaleIn('1000')]).toEqual([7, 0.5, 1000]);
    for (const text of ['', '0', '1001', '1:7', '-7']) expect(scaleIn(text), text).toBeNull();
    expect(scaleHint('8')).toBe('');
    expect(scaleHint('0')).toBe('A project is 1 : 0.01 to 1 : 1000.');
    expect(scaleHint('')).toBe('');
  });
});
