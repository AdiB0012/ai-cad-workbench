import { afterEach, describe, expect, it } from 'vitest';
import { mockSetSteering, mockSteerings } from './core/mock-steering';
import type { MockLayout } from './core/mock-assembly';
import { mockSkeleton } from './core/mock-assembly';
import MENU_TOOLS from './core/mock-tools.json';
import type { Bought, InputValue, MenuTool, ParameterView, SteeringView, TopView } from './core/types';
import { setLocale } from './i18n/index.svelte';
import { holds } from './menu/schema';
import { drawingOf, isRocker, offersOf, pictureText, servosOf, steeringCall, steeringFacts, steeringFields, steeringMeasure, type Around } from './steering';

afterEach(() => setLocale('en'));

const axis = (along: string, ...through_mm: InputValue[]) => ({ input: { axis: { axis: along, through_mm } }, intent: null });
const CAR: MockLayout = {
  places: {},
  skeleton: {
    deck: { input: { plane: { plane: 'XY' } }, intent: null },
    front_axle: axis('Y', 379, 0, 50),
    rear_axle: axis('Y', 0, 0, 50),
    kingpin_rear_left: axis('Z', 0, 104, 50),
    kingpin_rear_right: axis('Z', 0, -104, 50),
    kingpin_front_left: axis('Z', 379, { expr: 'kingpin_y' }, 50),
    kingpin_front_right: axis('Z', 379, { expr: '-kingpin_y' }, 50),
    lower_hinge_left: axis('X', 0, { expr: 'width / 4' }, 30),
    lower_hinge_right: axis('X', 0, { expr: '-width / 4' }, 30),
    upper_hinge_left: axis('X', 0, { expr: 'width / 4' }, 70),
    rocker_front_left: axis('Z', 300, 40, 80),
    rocker_front_right: axis('Z', 300, -40, 80),
    steering_line: axis('Y', 339, 0, 45),
  },
};
const parameter = (name: string, value: string): ParameterView => ({ name, expression: value, value, error: null, used_by: { features: [], parameters: [], elements: [], interfaces: [], places: [], joints: [] } }) as unknown as ParameterView;
const PARAMETERS = [parameter('kingpin_y', '104 mm'), parameter('width', '192 mm')];
const around = (layout = CAR, more: Partial<Around> = {}): Around => ({ skeleton: mockSkeleton(layout, PARAMETERS), steering: mockSteerings(layout, PARAMETERS), parameters: PARAMETERS, bought: [], ...more });
const SERVO = { item: { kind: 'component', component: { id: 'servo_a', maker: 'A', model: 'B', category: 'servo' } }, count: 1, at: [{ part: 'servo', feature: 'servo', count: 1 }] } as unknown as Bought;
const TOOL = (MENU_TOOLS as unknown as MenuTool[]).find(({ name }) => name === 'set_steering')!;

/** The car with the steering that the form starts with. */
function steered(change: Partial<ReturnType<typeof steeringFields>> = {}) {
  const now = around();
  const call = steeringCall({ ...steeringFields(null, now), ...change }, now.skeleton)!;
  const made = mockSetSteering(call, CAR, PARAMETERS, '2026-12-29T20:00:00Z');
  if ('code' in made) throw new Error(made.message);
  return { call, made, now: around(made.layout) };
}

describe('the form of a steering (F-412)', () => {
  it('finds the king pins, the rear axle, the rack and the length of the wishbones by itself', () => {
    const fields = steeringFields(null, around());
    expect(fields).toMatchObject({
      name: 'steering',
      left: 'kingpin_front_left',
      right: 'kingpin_front_right',
      rear: 'rear_axle',
      at: 'steering_line',
      turn: '45',
      // Bump steer: a rod is as long as the wishbone beside it, whatever the car becomes.
      rod: 'kingpin_y - (width / 4)',
    });
    const call = steeringCall(fields, around().skeleton)!;
    expect(call).toEqual({
      name: 'steering',
      kingpins: ['kingpin_front_left', 'kingpin_front_right'],
      rear: 'rear_axle',
      at: 'steering_line',
      ackermann_pct: 100,
      turn_deg: 45,
      lock_deg: 30,
      rod_mm: { expr: 'kingpin_y - (width / 4)' },
    });
    expect(holds(call, TOOL.input)).toBe(true);
  });

  it('leaves what it does not find for the user, and sends nothing before all is there', () => {
    const bare = around({ places: {}, skeleton: { a: axis('Z', 0, 40, 0), b: axis('Z', 0, -40, 0), c: axis('Y', -90, 0, 0) } });
    const fields = steeringFields(null, bare);
    expect([fields.left, fields.right, fields.rear, fields.at, fields.rod]).toEqual(['', '', '', '', '']);
    expect(steeringCall(fields, bare.skeleton)).toBeNull();
    const picked = { ...fields, left: 'a', right: 'b', rear: 'c', at: 'c', rod: '30' };
    expect(steeringCall(picked, bare.skeleton)).toMatchObject({ rod_mm: 30 });
    for (const without of [{ rod: '' }, { lock: ' ' }, { turn: '' }, { turn: 'half' }, { ackermann: '' }, { name: '' }]) {
      expect(steeringCall({ ...picked, ...without }, bare.skeleton), JSON.stringify(without)).toBeNull();
    }
  });

  it('asks for the holes of a rocker, and not for a rod or a horn', () => {
    const { skeleton } = around();
    expect(isRocker('rocker_front_left', skeleton)).toBe(true);
    expect(isRocker('steering_line', skeleton)).toBe(false);
    const call = steeringCall({ ...steeringFields(null, around()), at: 'rocker_front_left', horn: '12' }, skeleton)!;
    expect(call).toMatchObject({ at: 'rocker_front_left', apart_mm: 20 });
    expect(Object.keys(call)).not.toContain('rod_mm');
    expect(Object.keys(call)).not.toContain('horn_mm');
  });

  it('names the ball joints as soon as a king pin leans', () => {
    const fields = { ...steeringFields(null, around()), camber: '-1,5' };
    expect(steeringCall(fields, around().skeleton)).toMatchObject({ camber_deg: -1.5 });
    expect(steeringCall(fields, around().skeleton)).not.toHaveProperty('balls');
    const leant = { ...fields, caster: '8' };
    const call = steeringCall(leant, around().skeleton)!;
    expect(call).toMatchObject({ caster_deg: 8, balls: ['lower_hinge_left', 'upper_hinge_left'] });
    expect(holds(call, TOOL.input)).toBe(true);
    expect(steeringCall({ ...leant, upper: '' }, around().skeleton)).toBeNull();
  });

  it('takes a servo of the project, which says itself how far it turns', () => {
    expect(servosOf([SERVO, { ...SERVO, item: { ...SERVO.item, component: null } }])).toEqual(['servo']);
    const fields = steeringFields(null, around(CAR, { bought: [SERVO] }));
    expect([fields.servo, fields.turn]).toEqual(['servo', '']);
    const call = steeringCall(fields, around().skeleton)!;
    expect(call.servo).toBe('servo');
    expect(call).not.toHaveProperty('turn_deg');
  });

  it('opens a steering with the call that made it, and offers none of its own points', () => {
    const { call, now } = steered({ lock: '25', horn: '18' });
    const [steering] = now.steering as [SteeringView];
    const fields = steeringFields(steering, now);
    expect(steeringCall(fields, now.skeleton)).toEqual(call);
    // The other way to steer starts as in a new one.
    expect(steeringCall({ ...fields, at: 'rocker_front_left' }, now.skeleton)).toMatchObject({ apart_mm: 20 });
    const { pins, rear, level, racks, rockers } = offersOf(now.skeleton, now.steering);
    expect([...pins, ...rear, ...level].filter((name) => name.startsWith('steering_') && name !== 'steering_line')).toEqual([]);
    expect(rear).toContain('front_axle');
    expect(racks).toContain('steering_line');
    expect(rockers).toContain('rocker_front_left');
    expect(pins).not.toContain('deck');
    // Another one gets another name, since their parameters start with it.
    const more = { ...now, parameters: [...PARAMETERS, parameter('steering_arm', '32 mm')] };
    expect(steeringFields(null, more).name).toBe('steering_2');
    // One that somebody changed by hand keeps what its parameters still say. The form finds the rest.
    const { rear: _rear, at: _at, kingpins: _pins, ...said } = steering.input;
    const byHand = steeringFields({ ...steering, input: { ...said, lock_deg: 42 }, as_made: false }, more);
    expect(byHand).toEqual({ ...fields, lock: '42' });
  });

  it('takes the rods for as long as the wishbones whichever way the car drives', () => {
    // It drives toward -X, so its left side is at the lower end of Y.
    const left = { kingpin_front_left: axis('Z', 379, { expr: '-kingpin_y' }, 50), kingpin_front_right: axis('Z', 379, { expr: 'kingpin_y' }, 50) };
    const turned = { ...CAR, skeleton: { ...CAR.skeleton, ...left, lower_hinge_left: axis('X', 0, { expr: '-width / 4' }, 30) } };
    expect(steeringFields(null, around(turned)).rod).toBe('(-width / 4) - (-kingpin_y)');
    const typed = { ...turned, skeleton: { ...turned.skeleton, kingpin_front_left: axis('Z', 379, -104, 50), lower_hinge_left: axis('X', 0, -48, 30) } };
    expect(steeringFields(null, around(typed)).rod).toBe('56');
  });
});

describe('what the panel says of a steering', () => {
  it('names each length and turn in the language of the user', () => {
    const measure = steeringMeasure(steered().made.measure)!;
    const facts = () => Object.fromEntries(steeringFacts(measure).map(({ id, is }) => [id, is]));
    expect(facts()).toMatchObject({ lock: '30° inside, 23.67° outside', rods: '56 mm', radius: '944 mm at the outer king pin', off: '0.47° at most on the way: the outer wheel' });
    expect(facts().drive).toMatch(/^[\d.]+ mm between its joints, slides [\d.]+ mm each way$/);
    expect(facts().servo).toMatch(/^45° each way with a horn of [\d.]+ mm$/);
    setLocale('de');
    expect(facts().lock).toBe('30° innen, 23,67° außen');
    const rocker = steeringMeasure(steered({ at: 'rocker_front_left' }).made.measure)!;
    setLocale('en');
    expect(Object.fromEntries(steeringFacts(rocker).map(({ id, is }) => [id, is]))).toMatchObject({ servo: '45° each way', drive: expect.stringMatching(/^holes [\d.]+ mm from its axis$/) });
    // What removes one reports nothing.
    expect(steeringMeasure({})).toBeNull();
  });
});

describe('the picture of a steering from above', () => {
  const VIEW: TopView = {
    wheels: [
      { kingpin: [0, 104], turned_deg: 30, arm: [-26.9, 76.8], drive: [-40, 22.3], about: [-379, 760.4] },
      { kingpin: [0, -104], turned_deg: 23.7, arm: [-37.9, -109.5], drive: [-40, -53.6], about: [-379, 760.4] },
    ],
    pin: null,
    rear: [-379, 0],
    centre: [-379, 760.4],
    radius_mm: 943.9,
  };
  const inside = ({ width, height, ...drawing }: ReturnType<typeof drawingOf>, whole: boolean) => {
    const spots = [...drawing.wheels.flatMap(({ corners, kingpin, arm, rod }) => [...corners, kingpin, arm, rod]), ...(whole ? [...drawing.rears.flat(), ...drawing.about] : [])];
    return spots.every(([x, y]) => x >= 0 && x <= width && y >= 0 && y <= height);
  };

  it('has forward at the top, the left wheel at the left, and each wheel square to its axis', () => {
    const drawing = drawingOf(VIEW, true, 200);
    const [left, right] = drawing.wheels as [(typeof drawing.wheels)[0], (typeof drawing.wheels)[0]];
    expect(left.kingpin[0]).toBeLessThan(right.kingpin[0]);
    expect(drawing.rear[1]).toBeGreaterThan(drawing.front[1]);
    // To the left: the front of each tyre is left of its rear end.
    for (const { corners, hub, kingpin } of [left, right]) {
      const [frontLeft, frontRight, rearRight] = corners as [[number, number], [number, number], [number, number]];
      expect(frontRight[0]).toBeLessThan(rearRight[0]);
      expect(frontLeft[1]).toBeGreaterThan(frontRight[1]);
      // Its axis runs through the king pin to the point the car turns about.
      const [about] = drawing.about as [[number, number]];
      const slope = (a: [number, number], b: [number, number]) => (b[1] - a[1]) / (b[0] - a[0]);
      expect(slope(about, kingpin)).toBeCloseTo(slope(frontLeft, frontRight), 1);
      expect(slope(kingpin, hub)).toBeCloseTo(slope(frontLeft, frontRight), 6);
    }
    expect(drawing.about).toHaveLength(1);
    expect(drawing.about[0]![1]).toBeCloseTo(drawing.rear[1], 6);
    expect(inside(drawing, true)).toBe(true);
    expect(inside(drawingOf(VIEW, false, 200), false)).toBe(true);
  });

  it('shows two points when the wheels roll about different ones, and keeps the car large when they are far away', () => {
    const [left, right] = VIEW.wheels;
    const alike: TopView = { ...VIEW, wheels: [left, { ...right, turned_deg: 30, about: [-379, 552.4] }], centre: [-379, 656.4] };
    expect(drawingOf(alike, true, 200).about).toHaveLength(2);
    const far: TopView = { ...VIEW, wheels: [{ ...left, turned_deg: 4, about: [-379, 5524] }, { ...right, turned_deg: 3.9, about: [-379, 5524] }], centre: [-379, 5524] };
    const drawing = drawingOf(far, true, 200);
    expect(drawing.about[0]![0]).toBeLessThan(0);
    expect([drawing.outside, drawingOf(VIEW, true, 200).outside]).toEqual([true, false]);
    expect(drawing.wheels[1]!.kingpin[0] - drawing.wheels[0]!.kingpin[0]).toBeGreaterThan(20);
  });

  it('says in words what it shows', () => {
    const { measure } = steered().made;
    expect(pictureText(steeringMeasure(measure)!)).toBe('Seen from above at full lock: the inner wheel turned by 30°, the outer one by 23.67°. The car turns about a point 760 mm beside its middle, in line with the rear axle.');
  });
});
