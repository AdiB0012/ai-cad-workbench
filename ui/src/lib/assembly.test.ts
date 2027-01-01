import { describe, expect, it } from 'vitest';
import {
  elementCall,
  elementFields,
  elementKind,
  freeName,
  freePlace,
  layoutParameters,
  movedParts,
  placeCall,
  placeFields,
  quantity,
  skeletonMarks,
  standsText,
  unplaced,
} from './assembly';
import type { ElementView, InputValue, JointView, ParameterView, PartView, PlaceView } from './core';
import { NO_USERS } from './core/mock-parameters';
import type { CoreState } from './core-state.svelte';
import type { MessageKey } from './i18n/index.svelte';
import type { View } from './view.svelte';

const t = (key: MessageKey, params: Record<string, string | number> = {}) =>
  Object.keys(params).length === 0 ? key : `${key}(${Object.values(params).join(',')})`;

const parameter = (name: string, expression: string): ParameterView => ({ name, expression, value: null, error: null, used_by: NO_USERS });

function element(name: string, kind: ElementView['kind'], input: Record<string, InputValue>): ElementView {
  return { name, kind, input, frame: { kind, point: [1, 2, 3] }, error: null, intent: null };
}

function place(name: string, part: string, input: Record<string, InputValue> = { on: { skeleton: 'axle' } }): PlaceView {
  return { place: name, part, input: { part, ...input }, pose: null, waits: false, error: null, intent: null };
}

const BAY = element('battery_bay', 'space', { space: { from_mm: [{ expr: '-bay_length / 2' }, -25, 4], to_mm: [{ expr: 'bay_length / 2' }, 25, 24] } });
const AXLE = element('axle', 'axis', { axis: { axis: 'Y', through_mm: [{ expr: 'wheelbase / 2' }, 0, 30.5] } });

describe('the layout parameters (F-119)', () => {
  it('are the ones the skeleton and the places hang on, through other parameters too', () => {
    const parameters = [
      parameter('base', 'gap + 2 mm'),
      parameter('gap', '1 mm'),
      parameter('track', '200 mm'),
      parameter('wall', '2 mm'),
      parameter('wheelbase', '3 * base'),
    ];
    const wheel = place('wheel_fl', 'wheel', { on: { skeleton: 'axle' }, offset_mm: [0, { expr: 'track / 2' }, 0] });
    expect(layoutParameters({ parameters, skeleton: [AXLE], interfaces: [], places: [wheel], joints: [] }).map((p) => p.name)).toEqual(['base', 'gap', 'track', 'wheelbase']);
    expect(layoutParameters({ parameters, skeleton: [], interfaces: [], places: [], joints: [] })).toEqual([]);
  });

  it('end with parameters that name each other', () => {
    const parameters = [parameter('a', 'b'), parameter('b', 'a')];
    const point = element('p', 'point', { point_mm: [{ expr: 'a' }, 0, 0] });
    expect(layoutParameters({ parameters, skeleton: [point], interfaces: [], places: [], joints: [] }).map((p) => p.name)).toEqual(['a', 'b']);
  });
});

describe('the words for the layout', () => {
  it('say what an element is', () => {
    expect(elementKind(AXLE, t)).toBe('layout.kind.axis(Y)');
    expect(elementKind(element('floor', 'plane', { plane: { plane: 'XZ' } }), t)).toBe('layout.kind.plane(XZ)');
    expect(elementKind(element('p', 'point', { point_mm: [0, 0, 0] }), t)).toBe('layout.kind.point');
    expect(elementKind(BAY, t)).toBe('layout.kind.space');
  });

  it('list the parts a change moves, with their places', () => {
    const moves = [
      { place: 'wheel_fr', part: 'wheel' },
      { place: 'chassis', part: 'chassis' },
      { place: 'wheel_fl', part: 'wheel' },
      { place: 'spare', part: 'nose' },
    ];
    expect(movedParts(moves)).toBe('Chassis, Nose (spare), Wheel (wheel_fr, wheel_fl)');
  });

  it('find the parts without a place, and a free name for a new one', () => {
    const places = [place('wheel', 'wheel'), place('wheel_2', 'wheel')];
    const parts = [{ id: 'wheel' }, { id: 'nose' }] as PartView[];
    expect(unplaced(parts, places).map((p) => p.id)).toEqual(['nose']);
    expect(freePlace('nose', places)).toBe('nose');
    expect(freePlace('wheel', places)).toBe('wheel_3');
  });
});

describe('the element form (F-117)', () => {
  it('reads a number or an expression', () => {
    expect(quantity(' 12,5 ')).toBe(12.5);
    expect(quantity('-3')).toBe(-3);
    expect(quantity('wheelbase / 2')).toEqual({ expr: 'wheelbase / 2' });
    // A word is an expression too, so the core says what is wrong with it.
    expect(quantity('wide')).toEqual({ expr: 'wide' });
  });

  it('gives back the element it started from, whatever its kind', () => {
    for (const e of [
      AXLE,
      element('floor', 'plane', { plane: { plane: 'XY', offset_mm: { expr: 'ride_height' } } }),
      element('split', 'plane', { plane: { plane: 'YZ' } }),
      element('nose_mount', 'point', { point_mm: [180, -2.5, { expr: 'ride_height' }] }),
      BAY,
    ]) {
      expect(elementCall(elementFields(e))).toEqual({ name: e.name, ...e.input });
    }
  });

  it('makes no call while a value it needs is empty', () => {
    const fields = elementFields(null);
    expect(elementCall(fields)).toBeNull();
    expect(elementCall({ ...fields, name: ' axle ', intent: ' For the wheels ' })).toEqual({
      name: 'axle',
      axis: { axis: 'Y', through_mm: [0, 0, 0] },
      intent: 'For the wheels',
    });
    expect(elementCall({ ...fields, name: 'axle', at: ['', '0', '0'] })).toBeNull();
    // A plane does not need the point an axis runs through.
    expect(elementCall({ ...fields, name: 'floor', kind: 'plane', at: ['', '0', '0'] })).toEqual({ name: 'floor', plane: { plane: 'XY' } });
    expect(elementCall({ ...fields, name: 'bay', kind: 'space', to: ['120', '', '20'] })).toBeNull();
  });
});

describe('the place form (F-111)', () => {
  it('gives back the place it started from', () => {
    for (const input of [
      { on: { skeleton: 'axle' } },
      { anchor: { axis: 'Z' }, on: { skeleton: 'axle' }, flip: true, offset_mm: [0, { expr: 'track / 2' }, 0] },
      { anchor: { face: 'body.start' }, on: { skeleton: 'floor' }, turn_deg: [0, 0, 90] },
      { on: { interface: 'floor' }, offset_mm: [0, 0, 5] },
    ] as Record<string, InputValue>[]) {
      const view = place('wheel_fl', 'wheel', input);
      expect(placeCall(placeFields(view, 'wheel', 'wheel_fl', null, ''))).toEqual({ part: 'wheel', place: 'wheel_fl', ...input });
    }
  });

  it('makes no call for a mirrored place until the part gets something to stand on by itself (F-111)', () => {
    const view: PlaceView = { ...place('pod_right', 'pod_right', {}), mirrors: { mirrored: 'pod_left', across: 'centre', plane: 'XZ' } };
    expect(standsText(view, [place('pod_left', 'pod_left'), view], t)).toBe('layout.mirrorOf(Pod left)');
    expect(standsText(place('pod_left', 'pod_left'), [], t)).toBe('axle');
    const fields = placeFields(view, 'pod_right', 'pod_right', null, 'axle');
    expect([fields.on, placeCall(fields)]).toEqual(['', null]);
    expect(placeCall({ ...fields, on: 'axle' })).toEqual({ part: 'pod_right', on: { skeleton: 'axle' } });
  });

  it('leaves out the name when it is the part, and what says nothing', () => {
    const fields = placeFields(null, 'nose', 'nose', 'body.end', 'floor');
    expect(placeCall(fields)).toEqual({ part: 'nose', anchor: { face: 'body.end' }, on: { skeleton: 'floor' } });
    // Turned round means something for a face or an axis alone.
    expect(placeCall({ ...fields, held: 'origin', flip: true })).toEqual({ part: 'nose', on: { skeleton: 'floor' } });
  });

  it('puts a component of the library there as a part of its own, called like its place (F-404)', () => {
    const fields = { ...placeFields(null, '', 'motor', null, 'rear'), component: 'user-motor' };
    expect(placeCall({ ...fields, turn: ['0', '90', '0'] })).toEqual({ part: 'motor', component: 'user-motor', on: { skeleton: 'rear' }, turn_deg: [0, 90, 0] });
    expect(placeCall({ ...fields, place: '' })).toBeNull();
    expect(placeCall({ ...fields, component: '' })).toBeNull();
    const parts = [{ id: 'motor' }, { id: 'esc' }] as PartView[];
    expect(freeName('motor_brushless', parts, [place('motor_2', 'motor')])).toBe('motor_3');
    expect(freeName('battery', parts, [])).toBe('battery');
    expect(freeName('other', parts, [])).toBe('component');
  });

  it('gives a shock the length its place needs, where it comes and where it stands (ACW-244)', () => {
    const fields = { ...placeFields(null, '', 'shock', null, 'rear'), component: 'some-shock', length: ' 92,5 ' };
    expect(placeCall(fields)).toEqual({ part: 'shock', component: 'some-shock', length_mm: 92.5, on: { skeleton: 'rear' } });
    const stands = { ...placeFields(null, 'shock', 'shock_fl', null, 'rear'), stands: 'some-shock' };
    expect(placeCall({ ...stands, length: 'travel + 80' })).toEqual({
      part: 'shock',
      place: 'shock_fl',
      component: 'some-shock',
      length_mm: { expr: 'travel + 80' },
      on: { skeleton: 'rear' },
    });
    // Without a length it only moves, and what is no component has none.
    expect(placeCall(stands)).toEqual({ part: 'shock', place: 'shock_fl', on: { skeleton: 'rear' } });
    expect(placeCall({ ...stands, stands: '', length: '90' })).not.toHaveProperty('length_mm');
  });

  it('waits for a face, an element and every value', () => {
    const fields = placeFields(null, 'nose', 'nose', null, 'floor');
    expect(placeCall({ ...fields, held: 'face' })).toBeNull();
    expect(placeCall({ ...fields, on: '' })).toBeNull();
    expect(placeCall({ ...fields, place: ' ' })).toBeNull();
    expect(placeCall({ ...fields, offset: ['0', '', '0'] })).toBeNull();
  });
});

describe('the skeleton in the viewport (F-117)', () => {
  const core = (pendingChange: unknown) =>
    ({ skeleton: [AXLE, { ...AXLE, name: 'lost', frame: null }], interfaces: [], pendingChange }) as unknown as CoreState;
  const view = (layoutForm: unknown, guides = true) => ({ layoutForm, guides }) as View;

  it('draws each element that is somewhere, and the one whose form is open in the accent colour', () => {
    expect(skeletonMarks(core(null), view(null))).toEqual([{ frame: AXLE.frame, label: 'axle', accent: false }]);
    expect(skeletonMarks(core(null), view({ kind: 'element', name: 'axle' }))[0]?.accent).toBe(true);
  });

  it('draws where a waiting change puts an element, which then has the name', () => {
    const after = { kind: 'axis', point: [9, 0, 0], direction: [0, 1, 0] };
    const change = { skeleton: [{ name: 'axle', change: 'changed', fields: [], before: AXLE.frame, after }] };
    expect(skeletonMarks(core(change), view(null))).toEqual([
      { frame: AXLE.frame, label: null, accent: false },
      { frame: after, label: 'axle', accent: true },
    ]);
  });

  it('draws the axis of the joint in use, whose name stands where the element has its own (F-111)', () => {
    const axle = { point: [1, 2, 3], direction: [0, 1, 0] };
    const joint = (kind: string, at: object) => ({ joint: 'roll', kind, input: { at }, axle }) as unknown as JointView;
    expect(skeletonMarks(core(null), view(null), joint('revolute', { skeleton: 'axle' }))).toEqual([
      { frame: AXLE.frame, label: null, accent: false },
      { frame: { kind: 'axis', ...axle }, label: 'roll', accent: true },
    ]);
    expect(skeletonMarks(core(null), view(null), joint('ball', { axis: 'Z' }))).toEqual([
      { frame: AXLE.frame, label: 'axle', accent: false },
      { frame: { kind: 'point', point: [1, 2, 3] }, label: 'roll', accent: true },
    ]);
    // A joint whose face is gone is nowhere.
    expect(skeletonMarks(core(null), view(null), { ...joint('revolute', { face: 'pin.side' }), axle: null })).toHaveLength(1);
  });

  it('leaves only what the user works on with the guides off', () => {
    const names = (pending: unknown, form: unknown, joint: JointView | null = null) => skeletonMarks(core(pending), view(form, false), joint).map(({ label }) => label);
    expect(names(null, null)).toEqual([]);
    expect(names(null, { kind: 'element', name: 'axle' })).toEqual(['axle']);
    expect(names(null, { kind: 'element', name: null })).toEqual([]);
    // A place shows what its form has it stand on now, a new one too.
    expect(names(null, { kind: 'place', place: null, part: 'wheel', face: null, on: 'axle' })).toEqual(['axle']);
    expect(names(null, { kind: 'place', place: 'wheel_fl', part: 'wheel', face: null, on: 'floor' })).toEqual([]);
    const after = { kind: 'axis', point: [9, 0, 0], direction: [0, 1, 0] };
    expect(names({ skeleton: [{ name: 'axle', change: 'changed', fields: [], before: AXLE.frame, after }] }, null)).toEqual(['axle']);
    const roll = { joint: 'roll', kind: 'revolute', input: { at: { skeleton: 'axle' } }, axle: { point: [1, 2, 3], direction: [0, 1, 0] } } as unknown as JointView;
    expect(names(null, null, roll)).toEqual(['roll']);
  });
});
