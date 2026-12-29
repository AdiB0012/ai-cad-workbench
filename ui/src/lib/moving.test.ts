import { describe, expect, it } from 'vitest';
import { createMockCore } from './core/mock';
import { mockJointPositions, mockLiftTravel } from './core/mock-moving';
import type { Asked, ElementView, InterfaceView, JointsMoved, JointView, PlaceView, Pose, Vec3 } from './core';
import type { CoreState } from './core-state.svelte';
import {
  anchorOf,
  angleLine,
  angleRows,
  angleText,
  anchorsFor,
  elsewhere,
  firstLifted,
  freeJoint,
  jointCall,
  jointFields,
  jointWords,
  knobsOf,
  looseEnd,
  markedJoint,
  openWords,
  positionOf,
  positionText,
  rangeWords,
  shocksOf,
  stopAt,
  stopsOf,
  stopWords,
  travelWords,
} from './moving';
import type { View } from './view.svelte';

const Z: Vec3 = [0, 0, 1];
const joint = (name: string, more: Partial<JointView> = {}): JointView => ({
  joint: name,
  kind: 'revolute',
  moves: name,
  on: null,
  carries: [],
  in_loop_with: [],
  input: {},
  axle: { point: [0, 0, 0], direction: Z },
  range: { lowest: -30, highest: 30, free: false },
  waits: false,
  error: null,
  intent: null,
  ...more,
});
const place = (name: string, on: Record<string, string> = { skeleton: 'floor' }, part = name): PlaceView => ({
  place: name,
  part,
  input: { part, on },
  pose: null,
  waits: false,
  error: null,
  intent: null,
});
const element = (name: string, kind: ElementView['kind']): ElementView => ({ name, kind, input: {}, frame: null, error: null, intent: null });
const SKELETON = [element('floor', 'plane'), element('king_pin', 'axis'), element('ball_top', 'point'), element('bay', 'space')];
const MOUNT: InterfaceView = { name: 'mount', input: {}, holes: [], taken: [], error: null, intent: null };

describe('the stops of a slider (F-111)', () => {
  it('hold 0, both ends and round values between them', () => {
    const steer = stopsOf(-30, 30, '°');
    expect(steer.slice(0, 3)).toEqual([-30, -29.5, -29]);
    expect(steer).toContain(0);
    expect(steer.at(-1)).toBe(30);
    const travel = stopsOf(-7.25, 12.33, 'mm');
    expect([travel[0], travel[1], travel.at(-2), travel.at(-1)]).toEqual([-7.25, -7.2, 12.3, 12.33]);
    expect(travel).toContain(0);
  });

  it('are a degree apart all the way round, and none is there twice', () => {
    const round = stopsOf(-180, 180, '°');
    expect(round).toHaveLength(361);
    expect(new Set(round).size).toBe(361);
    // A small slide keeps fine steps, however short it is.
    expect(stopsOf(0, 0.5, 'mm').slice(0, 3)).toEqual([0, 0.005, 0.01]);
    expect(stopsOf(0, 1e-9, 'mm').length).toBeLessThan(400);
  });

  it('take the one nearest to where the core says the joint is', () => {
    const [knob] = knobsOf(joint('steer'));
    expect(knob!.stops[stopAt(knob!, 29.9)]).toBe(30);
    expect(knob!.stops[stopAt(knob!, 0)]).toBe(0);
  });

  it('are one slider for a turn or a slide, three for a ball and none for what cannot move', () => {
    const names = (more: Partial<JointView>) => knobsOf(joint('a', more)).map(({ name, unit }) => `${name} ${unit}`);
    expect(names({})).toEqual(['null °']);
    expect(names({ kind: 'slider' })).toEqual(['null mm']);
    expect(names({ kind: 'ball', range: { lowest: 0, highest: 20, free: false } })).toEqual(['tilt °', 'side °', 'spin °']);
    expect(names({ kind: 'fixed', range: null, axle: null })).toEqual([]);
    expect(names({ axle: null, range: null })).toEqual([]);
  });
});

describe('what the panel says of a joint', () => {
  const places = [place('chassis'), place('wheel_fl', { skeleton: 'floor' }, 'wheel')];
  it('names what it does and on what, and how far it goes', () => {
    expect(jointWords(joint('a', { on: 'chassis' }), places)).toBe('turns on Chassis');
    expect(jointWords(joint('a', { on: 'wheel_fl', kind: 'slider' }), places)).toBe('slides on wheel_fl');
    expect(jointWords(joint('a'), places)).toBe('turns');
    expect(rangeWords(joint('a'))).toBe('-30° to 30°');
    expect(rangeWords(joint('a', { range: { lowest: -180, highest: 180, free: true } }))).toBe('all the way round');
    expect(rangeWords(joint('a', { kind: 'slider', range: { lowest: 0, highest: 12.5, free: false } }))).toBe('0 mm to 12.5 mm');
    expect(rangeWords(joint('a', { kind: 'ball', range: { lowest: 0, highest: 20, free: false } }))).toBe('tilts by up to 20°');
    expect(rangeWords(joint('a', { kind: 'fixed', range: null }))).toBeNull();
    expect(positionText(-0.001, '°')).toBe('0°');
  });

  it('marks the axis of the open form, else of the joint moved last, and none that its carrier took along', () => {
    const joints = [joint('steer', { moves: 'upright' }), joint('roll', { moves: 'wheel', on: 'upright' })];
    const at = (poses: JointsMoved['poses'], moved: string[], form: string | null) =>
      markedJoint(
        { joints, jointsMoved: { positions: {}, poses } } as unknown as CoreState,
        { moved: moved.map((name) => ({ joint: name, position: [1] })), layoutForm: form === null ? null : { kind: 'joint', name: form } } as unknown as View,
      )?.joint ?? null;
    const turned: Pose = { rotation: [[1, 0, 0], [0, 1, 0], [0, 0, 1]], move_mm: [1, 0, 0] };
    expect(at({}, [], null)).toBeNull();
    expect(at({}, ['steer', 'roll'], null)).toBe('roll');
    expect(at({}, ['steer'], 'roll')).toBe('roll');
    expect(at({ upright: turned }, ['steer', 'roll'], null)).toBeNull();
    expect(at({ upright: turned }, ['roll', 'steer'], null)).toBe('steer');
  });

  it('a joint nobody moved is at 0', () => {
    const core = { jointsMoved: { positions: { roll: [12] }, poses: {} } } as unknown as CoreState;
    expect(positionOf(core, joint('roll'))).toEqual([12]);
    expect(positionOf(core, joint('steer'))).toEqual([0]);
    expect(positionOf(core, joint('top', { kind: 'ball' }))).toEqual([0, 0, 0]);
  });
});

describe('what the panel says of a loop', () => {
  const joints = [
    joint('lower_in', { moves: 'arm', range: { lowest: -20, highest: 40, free: false }, in_loop_with: ['lower_out'] }),
    joint('lower_out', { moves: 'upright', on: 'arm', kind: 'ball', in_loop_with: ['lower_in'] }),
    joint('roll', { moves: 'wheel', on: 'upright', range: { lowest: -180, highest: 180, free: true } }),
    joint('rod', { moves: 'damper', kind: 'slider', range: { lowest: 80, highest: 100, free: false } }),
  ];

  it('is how far a part is lifted, and which joint ends it at which value', () => {
    const at = (joint: string, highest: boolean) => ({ joint: { joint, highest } });
    expect(travelWords({ lowest: -17.1, highest: 24.55, ends: [at('lower_in', false), at('rod', true)] }, { joints, places: [] })).toEqual([
      'Up to 24.55 mm, where rod is at its end, 100 mm.',
      'Down to -17.1 mm, where lower_in is at its end, -20°.',
    ]);
    expect(travelWords({ lowest: 0, highest: 3, ends: [null, 'reach'] }, { joints, places: [] })).toEqual(['Up to 3 mm, where two of the parts stand in line and reach no further.', 'Down to 0 mm.']);
    // A joint that is gone meanwhile has a name only.
    expect(stopWords(at('gone', true), { joints, places: [] })).toBe('gone is at its end');
  });

  it('calls the rod of a shock by its place, and says at which length it ends', () => {
    const shock = { rod: 'shock_fl/damper', length_mm: 92, shortest_mm: 75, longest_mm: 110, rod_faces: [], spring_faces: [] };
    const places = [{ ...place('shock_fl', {}, 'damper'), shock }, place('arm')];
    const at = (highest: boolean) => stopWords({ joint: { joint: shock.rod, highest } }, { joints, places });
    expect(at(false)).toBe('shock_fl is pushed together as far as it goes, 75 mm');
    expect(at(true)).toBe('shock_fl is pulled out as far as it goes, 110 mm');
    const open = { joint: shock.rod, gap_mm: 2, gap_deg: 0, places: ['arm', 'shock_fl'] };
    expect(openWords(open, places)).toContain('at shock_fl 2 mm are missing');
    // A shock that no joint holds has nothing to move it by.
    expect(shocksOf(places, joints)).toEqual([]);
    const [held] = shocksOf(places, [joint('shock_in', { kind: 'fixed', moves: 'shock_fl' })]);
    expect(held?.place).toBe('shock_fl');
    expect(rangeWords(held!.slides)).toBe('75 mm to 110 mm');
    const core = { jointsMoved: { positions: {}, poses: {} } } as unknown as CoreState;
    expect(positionOf(core, held!.slides)).toEqual([92]);
  });

  it('names the parts that do not meet, and by how much', () => {
    const places = [place('arm'), place('upright_fl', { skeleton: 'floor' }, 'upright')];
    const open = { joint: 'lower_out', gap_mm: 2.5, gap_deg: 0, places: ['arm', 'upright_fl'] };
    expect(openWords(open, places)).toBe('Arm, upright_fl do not meet: at lower_out 2.5 mm are missing, however they are turned. They stay in their places.');
    expect(openWords({ ...open, gap_mm: 0.001, gap_deg: 4 }, places)).toContain('lean 4° from each other');
    // What still counts as meeting is not what is wrong.
    expect(openWords({ ...open, gap_mm: 0.009, gap_deg: 0.02 }, places)).toContain('lean 0.02° from each other');
  });

  it('says why a part is drawn elsewhere: a joint is moved, or the joints bring the parts together', () => {
    const poses = { arm: { rotation: [[1, 0, 0], [0, 1, 0], [0, 0, 1]], move_mm: [0, 2, 0] } } as JointsMoved['poses'];
    const away = (shown: JointsMoved['poses'], asked: Asked[]) => elsewhere({ jointsMoved: { positions: {}, poses: shown } }, { moved: asked });
    const asked: Asked[] = [{ joint: 'lower_in', position: [0] }];
    expect([away({}, []), away({}, asked), away(poses, asked), away(poses, [])]).toEqual([null, null, 'moved', 'meet']);
  });

  it('is first about a wheel, then about a part that nothing hangs on', () => {
    expect(firstLifted(['arm', 'upright', 'wheel'], joints)).toBe('wheel');
    expect(firstLifted(['arm', 'upright'], joints.filter(({ joint: name }) => name !== 'roll'))).toBe('upright');
    expect(firstLifted([], joints)).toBeNull();
  });
});

describe('the form of a joint', () => {
  it('offers only what a joint of the kind can be at, and starts at what the part stands on', () => {
    expect(anchorsFor('revolute', SKELETON, [MOUNT])).toEqual({ skeleton: ['skeleton.king_pin'], interfaces: ['interface.mount'] });
    expect(anchorsFor('slider', SKELETON, []).skeleton).toEqual(['skeleton.floor', 'skeleton.king_pin']);
    expect(anchorsFor('ball', SKELETON, []).skeleton).toEqual(['skeleton.ball_top']);
    expect(anchorOf('revolute', place('upright', { skeleton: 'king_pin' }), SKELETON, [])).toBe('skeleton.king_pin');
    // A ball sits on a bolt of the part it hangs on, so a line is enough there.
    expect(anchorsFor('ball', SKELETON, [], true).skeleton).toEqual(['skeleton.king_pin', 'skeleton.ball_top']);
    // A part does not turn about a plane, so its own axis is the start.
    expect(anchorOf('revolute', place('upright'), SKELETON, [])).toBe('axis.Z');
    expect(anchorOf('revolute', place('mount', { interface: 'mount' }), SKELETON, [MOUNT])).toBe('interface.mount');
  });

  it('starts with a part that nothing moves yet, and a free name', () => {
    const joints = [joint('chassis_joint', { moves: 'chassis' })];
    expect(looseEnd([place('chassis'), place('wheel')], joints)).toBe('wheel');
    expect(looseEnd([], [])).toBe('');
    expect(freeJoint('wheel', joints)).toBe('wheel_joint');
    expect(freeJoint('chassis', joints)).toBe('chassis_joint_2');
  });

  it('sends what the tool takes, each kind with its own range', () => {
    const fields = jointFields(null, 'upright', 'skeleton.king_pin', 'steer');
    expect(jointCall(fields)).toEqual({ name: 'steer', kind: 'revolute', moves: 'upright', at: { skeleton: 'king_pin' } });
    expect(jointCall({ ...fields, on: 'arm', free: false, turn: ['-lock', '30'], intent: ' It steers ' })).toEqual({
      name: 'steer',
      kind: 'revolute',
      moves: 'upright',
      on: 'arm',
      at: { skeleton: 'king_pin' },
      range_deg: [{ expr: '-lock' }, 30],
      intent: 'It steers',
    });
    expect(jointCall({ ...fields, kind: 'slider', at: 'face', face: 'body.end', slide: ['0', '12,5'] })).toMatchObject({ at: { face: 'body.end' }, range_mm: [0, 12.5] });
    expect(jointCall({ ...fields, kind: 'ball', at: 'interface.mount', tilt: '15' })).toMatchObject({ at: { interface: 'mount' }, tilt_deg: 15 });
    expect(jointCall({ ...fields, kind: 'fixed' })).toEqual({ name: 'steer', kind: 'fixed', moves: 'upright' });
  });

  it('sends nothing while a field it needs is empty', () => {
    const fields = jointFields(null, 'upright', 'axis.Z', 'steer');
    expect(jointCall({ ...fields, name: ' ' })).toBeNull();
    expect(jointCall({ ...fields, moves: '' })).toBeNull();
    expect(jointCall({ ...fields, at: 'face' })).toBeNull();
    expect(jointCall({ ...fields, on: 'arm', onAt: 'face' })).toBeNull();
    expect(jointCall({ ...fields, free: false, turn: ['', '30'] })).toBeNull();
    expect(jointCall({ ...fields, kind: 'ball', tilt: '' })).toBeNull();
    // An empty range of another kind is none of this one's.
    expect(jointCall({ ...fields, slide: ['', ''] })).not.toBeNull();
  });

  it('opened on a joint makes the call that made it', () => {
    for (const input of [
      { kind: 'revolute', moves: 'upright', on: 'arm', at: { skeleton: 'king_pin' }, range_deg: [{ expr: '-lock' }, 30] },
      { kind: 'revolute', moves: 'wheel', at: { axis: 'Z' } },
      { kind: 'slider', moves: 'arm', at: { face: 'body.end' }, range_mm: [0, { expr: 'travel' }] },
      { kind: 'ball', moves: 'rod', at: { interface: 'mount' }, tilt_deg: 20 },
      { kind: 'ball', moves: 'rod', on: 'arm', at: { face: 'eye.wall' }, on_at: { face: 'pin.side' }, tilt_deg: 20 },
      { kind: 'revolute', moves: 'rod', on: 'arm', at: { axis: 'Z' }, on_at: { skeleton: 'king_pin' } },
      { kind: 'fixed', moves: 'rod', on: 'arm' },
    ] as const) {
      const made = joint('a', { kind: input.kind, moves: input.moves, on: 'on' in input ? input.on : null, input: structuredClone(input) as unknown as JointView['input'] });
      expect(jointCall(jointFields(made, '', '', ''))).toEqual({ name: 'a', ...input });
    }
  });
});

describe('the mocked core', () => {
  it('moves what hangs on a joint along with it, and holds both limits', async () => {
    const core = createMockCore();
    await core.invoke('project_open', { folder: '/projects/steered' });
    const { places, joints } = (await core.invoke('project_snapshot')).slices;
    expect(joints.map(({ joint: name, range }) => [name, range?.lowest, range?.highest])).toEqual([['bump', -4, 12], ['roll', -180, 180], ['steer', -30, 30]]);
    const { positions, poses } = mockJointPositions(places, joints, [{ joint: 'steer', position: [90] }]);
    expect(positions).toEqual({ bump: [0], roll: [0], steer: [30] });
    expect(Object.keys(poses).sort()).toEqual(['upright', 'wheel']);
    const wheel = poses.wheel!.move_mm;
    // 12 mm beside the king pin, turned about it by 30 degrees.
    expect(wheel[0]).toBeCloseTo(70 - 12 * Math.sin(Math.PI / 6), 6);
    expect(wheel[1]).toBeCloseTo(70 + 12 * Math.cos(Math.PI / 6), 6);
    const bumped = mockJointPositions(places, joints, [{ joint: 'bump', position: [12] }]);
    expect(Object.keys(bumped.poses).sort()).toEqual(['arm', 'upright', 'wheel']);
  });

  it('lifts a wheel on two arms, which end the travel, and leaves arms of two lengths alone', async () => {
    const core = createMockCore();
    await core.invoke('project_open', { folder: '/projects/wishbones' });
    const { places, joints } = (await core.invoke('project_snapshot')).slices;
    expect(joints.find(({ joint: name }) => name === 'lower_in')).toMatchObject({ in_loop_with: ['lower_out', 'upper_in', 'upper_out'], carries: ['upright', 'wheel'] });
    const travel = mockLiftTravel(places, joints, [], 'wheel')!;
    expect(travel.ends).toEqual([{ joint: { joint: 'lower_in', highest: false } }, { joint: { joint: 'upper_in', highest: true } }]);
    expect([travel.lowest, travel.highest]).toEqual([expect.closeTo(-50 * Math.sin(Math.PI / 9), 6), expect.closeTo(25, 6)]);
    expect(mockLiftTravel(places, joints, [], 'chassis')).toBeNull();
    const up = mockJointPositions(places, joints, [{ place: 'wheel', up_mm: 25 }]);
    expect(up.poses.wheel!.move_mm[2]).toBeCloseTo(50, 6);
    expect(up.positions.lower_in![0]).toBeCloseTo(30, 6);
    expect(up.follows).toEqual(['lower_out', 'upper_out']);
    expect(mockJointPositions(places, joints, [{ joint: 'lower_in', position: [40] }]).stopped).toEqual({ joint: { joint: 'upper_in', highest: true } });
    await core.invoke('edit_call', { tool: 'set_parameter', input: { name: 'upper_arm', value: '52 mm' }, label: 'Longer', based_on: 0 });
    const longer = (await core.invoke('project_snapshot')).slices;
    const open = mockJointPositions(longer.places, longer.joints, []);
    expect(open.open).toEqual([{ joint: 'upper_out', gap_mm: expect.closeTo(2, 6), gap_deg: 0, places: ['lower_arm', 'upper_arm', 'upright'] }]);
    expect([open.poses, open.lifts]).toEqual([{}, undefined]);
  });

  it('says how the wheel stands: a steered one turns its toe, and one on two equal arms stays upright', async () => {
    const core = createMockCore();
    await core.invoke('project_open', { folder: '/projects/steered' });
    const { places, joints } = (await core.invoke('project_snapshot')).slices;
    const turned = (degrees: number) => mockJointPositions(places, joints, [{ joint: 'steer', position: [degrees] }]).wheels;
    expect(turned(0)).toEqual({ wheel: { camber_deg: 0, toe_deg: 0, caster_deg: 0, kingpin_deg: 0 } });
    // The left wheel, turned to the left, points out.
    expect(turned(30)).toEqual({ wheel: { camber_deg: 0, toe_deg: -30, caster_deg: 0, kingpin_deg: 0 } });
    await core.invoke('project_open', { folder: '/projects/wishbones' });
    const corner = (await core.invoke('project_snapshot')).slices;
    const { wheel } = mockLiftTravel(corner.places, corner.joints, [], 'upright')!;
    expect(wheel!.place).toBe('wheel');
    expect(wheel!.at.map(({ up_mm, ...angles }) => [Math.round(up_mm), Object.values(angles)])).toEqual([[-17, [0, 0, 0, 0]], [0, [0, 0, 0, 0]], [25, [0, 0, 0, 0]]]);
  });
});

describe('the angles of a wheel', () => {
  const at = [
    { up_mm: -10, camber_deg: 0.5, toe_deg: 0 },
    { up_mm: 0, camber_deg: 0, toe_deg: 0.02 },
    { up_mm: 10, camber_deg: -1.5, toe_deg: 0 },
  ];

  it('are listed with their way, and an angle the wheel does not have is left out', () => {
    const rows = angleRows({ camber_deg: 0, toe_deg: 0.02 }, at);
    expect(rows.map(({ angle, now }) => [angle, now])).toEqual([['camber', 0], ['toe', 0.02]]);
    expect(rows[0]!.way).toEqual([{ up: -10, is: 0.5 }, { up: 0, is: 0 }, { up: 10, is: -1.5 }]);
    expect(angleRows({ camber_deg: 0, toe_deg: 0, caster_deg: 5, kingpin_deg: 8 }, [])[3]).toEqual({ angle: 'kingpin', now: 8, way: [] });
  });

  it('make a line from edge to edge, with the wheel on it where it stands', () => {
    const [camber, toe] = angleRows({ camber_deg: 0, toe_deg: 0.02 }, at);
    expect(angleLine(camber!, 0, 60, 16)).toEqual({ points: '0,0 30,4 60,16', dot: { x: 30, y: 4 } });
    // Two hundredths of a degree stay as flat as they are.
    expect(angleLine(toe!, 25, 60, 16)).toEqual({ points: '0,8.16 30,7.84 60,8.16', dot: { x: 60, y: 7.84 } });
    expect(angleLine({ ...camber!, way: [] }, 0, 60, 16)).toBeNull();
  });

  it('are written to a tenth of a degree, with their sign', () => {
    expect([1.46, -0.04, 0, -12.26].map(angleText)).toEqual(['+1.5°', '0.0°', '0.0°', '-12.3°']);
  });
});
