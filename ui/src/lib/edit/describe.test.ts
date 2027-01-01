import { afterEach, describe as suite, expect, it } from 'vitest';
import tools from '../core/mock-tools.json';
import type { InputValue } from '../core/types';
import { isMessageKey, setLocale } from '../i18n/index.svelte';
import { learnNames } from '../names.svelte';
import { describe, describeOne, fieldKey, fieldLabel, fieldPlace, fieldUnit } from './describe';
import { fieldText, isScalar, propertyRows } from './fields';
import golden from './golden-inputs.json';

const LOCALES = ['en', 'de'] as const;

afterEach(() => {
  setLocale('en');
  learnNames([], null);
});

suite('the features of the golden projects (F-900, ACW-216)', () => {
  // The panel writes these itself. A name of a face, such as `floor.end`, and
  // what a user typed, such as `plate_l / 2`, stay as they are.
  const features = golden as unknown as { part: string; kind: string; inputs: Record<string, InputValue> }[];

  for (const locale of LOCALES) {
    it(`have no code, no quoted id and no JSON in their properties (${locale})`, () => {
      setLocale(locale);
      for (const { part, kind, inputs } of features) {
        const names: string[] = [];
        for (const row of propertyRows(inputs)) {
          const at = `${part} ${kind} ${row.path}`;
          const label = fieldLabel(row.path);
          names.push(label);
          expect(fieldKey(row.path), at).not.toBeNull();
          expect(label, at).not.toMatch(/[_{}"[\]]/);
          const lines = describe(row.path, row.value, part);
          expect(lines.length, at).toBeGreaterThan(0);
          // An input the panel edits stands in its field as it is typed.
          for (const line of isScalar(row.value) ? [...lines, fieldText(row.value)] : lines) {
            expect(line, at).not.toMatch(/[{}"]|\[object|undefined|null|NaN|\b[A-Z]+_[A-Z_]+\b/);
            expect(line, at).not.toBe('');
          }
        }
        // Two fields of one feature never share a name.
        expect(new Set(names).size, `${part} ${kind}: ${names.join(', ')}`).toBe(names.length);
      }
    });
  }
});

interface Schema {
  properties?: Record<string, Schema>;
  oneOf?: Schema[];
  anyOf?: Schema[];
  enum?: unknown[];
  items?: Schema;
}

/** The paths of a tool's fields as the panel lists them: those of a group, and the group itself where it can be a list or a word. */
function rowsOf(schema: Schema): [string, Schema][] {
  const options = (of: Schema): Schema[] => [of, ...(of.oneOf ?? []), ...(of.anyOf ?? [])].flatMap((s) => (s === of ? [s] : options(s)));
  return Object.entries(schema.properties ?? {}).flatMap(([field, value]) => {
    const inner = options(value).flatMap((s) => Object.entries(s.properties ?? {}).filter(([name]) => name !== 'expr'));
    const own: [string, Schema][] = inner.length === 0 || options(value).some((s) => s.items) ? [[field, value]] : [];
    return [...own, ...inner.map(([name, of]): [string, Schema] => [`${field}.${name}`, of])];
  });
}

suite('every field of the tools that add a feature', () => {
  // `reason` and `intent` say why the feature exists: the panel shows them apart.
  const apart = ['id', 'part', 'intent', 'reason', 'name'];
  // A joint and a ready-made part make several features, and have a form of their own.
  const adds = (tools as unknown as { id: string; input: Schema }[]).filter(
    (tool) => tool.id.startsWith('add_') && !['add_joint@1', 'add_ready_part@1'].includes(tool.id),
  );

  it('has a name in both languages, so that none shows as the tools write it', () => {
    expect(adds.length).toBeGreaterThan(15);
    for (const { id, input } of adds) {
      for (const [path] of rowsOf(input)) {
        if (!apart.includes(path)) expect(fieldKey(path), `${id} ${path}`).not.toBeNull();
      }
    }
  });

  it('says a choice in words', () => {
    for (const { id, input } of adds) {
      for (const [path, schema] of rowsOf(input)) {
        for (const choice of schema.enum ?? []) {
          if (typeof choice !== 'string') continue;
          expect(describeOne(path, choice, 'cover'), `${id} ${path}`).not.toMatch(/_|\./);
        }
      }
    }
  });
});

suite('values in words', () => {
  it('gives a position as X and Y with their unit', () => {
    const at = [
      { id: 'a', at_mm: [10, -5.5] },
      { id: 'b', at_mm: [{ expr: 'plate_l / 2' }, 0] },
    ];
    expect(describe('at', at, 'cover')).toEqual(['X 10 mm, Y -5.5 mm', 'X plate_l / 2, Y 0 mm']);
    setLocale('de');
    expect(describe('at', at, 'cover')[0]).toBe('X 10 mm, Y -5,5 mm');
  });

  it('says which end of a joint slopes', () => {
    const at = [{ id: 'l1', at_mm: [40, 12], toward_deg: 180, sloped: 'end' }];
    expect(describe('at', at, 'cover')).toEqual(['X 40 mm, Y 12 mm, pointing to 180°, one end sloped by 45°']);
    expect([fieldLabel('sloped'), describeOne('sloped', 'end', 'cover')]).toEqual(['End that slopes by 45°', 'The end of the run']);
    expect([fieldLabel('tip_mm'), describeOne('tip_mm', 1.3, 'cover')]).toEqual(['Width of the tip', '1.3 mm']);
  });

  it('says how a plane is tilted, and names each field of it (F-101)', () => {
    const on = { plane: 'XY', offset_mm: 20, tilt: { about: 'Y', angle_deg: 22.5, hinge_mm: { expr: 'bend_r' } } };
    expect(describeOne('on', on, 'cover')).toBe('XY, 20 mm away, tilted 22.5° about Y, hinge at bend_r');
    expect(describeOne('on.tilt', { about: 'X', angle_deg: 5 }, 'cover')).toBe('tilted 5° about X');
    // With its unit as the tools name it, and without as the part's file does.
    expect(['about', 'angle_deg', 'hinge_mm'].map((field) => fieldLabel(`on.tilt.${field}`))).toEqual(['Tilt axis', 'Tilt', 'Hinge at']);
    expect(['on.tilt', 'on.tilt.angle', 'on.tilt.hinge'].map(fieldLabel)).toEqual(['Tilt', 'Tilt', 'Hinge at']);
  });

  it('calls features by their names, and leaves faces as they are picked', () => {
    expect(describe('features', ['screw_hole', 'rib'], 'cover')).toEqual(['Screw hole', 'Rib']);
    expect(describeOne('on.face', 'floor.end', 'cover')).toBe('floor.end');
    expect(describe('edges', [{ edge: ['block.end', 'block.side[e_front]'] }], 'cover')).toEqual(['between block.end and block.side[e_front]']);
    expect(describeOne('axis.sketch_line', 'section.e_axis', 'cover')).toBe('E axis of Section');
  });

  it('says a shape, its sizes and its place', () => {
    const rect = { id: 'plate', rect: { centre_mm: [0, 0], length_mm: 60, width_mm: { expr: 'plate_w' }, corner_radius_mm: 5 } };
    expect(describe('entities', [rect], 'cover')).toEqual(['Plate: rectangle 60 mm × plate_w, centre at X 0 mm, Y 0 mm, corners R 5 mm']);
  });

  it('says a wing by its profile, and a smooth curve by its ends (F-101)', () => {
    const wing = { naca: '6412', leading_edge_mm: [0, 0], chord_mm: 45 };
    expect(describe('entities', [{ id: 'main', wing }], 'cover')).toEqual(['Main: wing NACA 6412, chord 45 mm, nose at X 0 mm, Y 0 mm']);
    expect(describe('entities', [{ id: 'main', wing: { ...wing, angle_deg: -8, flipped: true, trailing_edge_mm: 1 } }], 'cover')[0]).toMatch(
      /, turned by -8°, upside down, tail 1 mm thick$/,
    );
    // A chord that a parameter of that name holds says it once (ACW-274).
    for (const [expr, says] of [['chord', 'chord'], ['rear_chord', 'rear_chord'], ['depth', 'chord depth']] as const) {
      expect(describe('entities', [{ id: 'main', wing: { ...wing, chord_mm: { expr } } }], 'cover')[0]).toContain(`wing NACA 6412, ${says}, nose at`);
    }
    const points_mm = [[0, 0], [10, 5], [{ expr: 'reach' }, 0]];
    expect(describe('entities', [{ id: 'back', spline: { points_mm, smooth: 'start' } }, { id: 'skin', spline: { points_mm, closed: true } }], 'cover')).toEqual([
      'Back: smooth curve through 3 points, from X 0 mm, Y 0 mm to X reach, Y 0 mm, smooth at its start',
      'Skin: closed smooth curve through 3 points',
    ]);
  });

  it('shows a field nobody wrote words for without the way the file writes it', () => {
    expect(fieldLabel('draft_angle_deg')).toBe('Draft angle');
    expect(describeOne('later', { some_part: 1, other: { deep_mm: 2 } }, 'cover')).toBe('Some part: 1, Other: 2 mm');
  });

  it('names a field with its unit, and a place in a list', () => {
    expect([fieldLabel('distance_mm'), fieldUnit('distance_mm')]).toEqual(['Distance', 'mm']);
    expect([fieldLabel('polar.angle_deg'), fieldUnit('polar.angle_deg')]).toEqual(['Angle', '°']);
    expect([fieldLabel('polar.count'), fieldUnit('polar.count')]).toEqual(['Count', '']);
    expect(fieldPlace('set.at[1].at_mm[0]')).toBe('Position 2, X');
    expect(fieldPlace('entities[0].rect.width')).toBe('Width');
    expect(fieldPlace('entities[0].wing.leading_edge[1]')).toBe('Nose, Y');
    expect(fieldPlace('entities[0].spline.points[2][0]')).toBe('Point 3, X');
  });

  it('names the fields of the layout as their form does', () => {
    const named = ['point_mm[1]', 'axis.through_mm[0]', 'plane.offset_mm', 'offset_mm[1]', 'offset[2]', 'turn_deg[2]'].map(fieldPlace);
    expect(named).toEqual(['At Y', 'Through X', 'Offset', 'Offset Y', 'Offset Z', 'Turn Z']);
    // A sketch's own distance from its face is another one.
    expect(fieldPlace('on.offset_mm')).toBe('Offset from the plane');
    setLocale('de');
    expect(fieldPlace('offset_mm[1]')).toBe('Versatz Y');
  });

  it('takes no sentence of the panel for a name of a field', () => {
    expect(fieldPlace('entities[0].point')).toBe('Point');
  });

  it('has a text for every key it asks for', () => {
    expect(['property.item.mount.holes', 'property.item.shaft', 'property.expect.all'].every(isMessageKey)).toBe(true);
  });
});
