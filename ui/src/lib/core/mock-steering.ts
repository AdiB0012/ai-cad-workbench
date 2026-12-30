// `set_steering` in the mocked core (F-412), as crates/acw-tools/src/steering.rs
// gives it, with its arithmetic cut down: the wheels turn as the Ackermann
// condition says, but the arms only have about their real length, and the
// steering stands behind the king pins. The window shows what the call
// answers, never what this file works out.
import { frameOf, type MockLayout, type Refused } from './mock-assembly';
import { resolve } from './mock-model';
import type { InputValue, IntentView, ParameterView, Seen, SteeringMeasure, SteeringView, Vec3, WheelSeen } from './types';

type Input = Record<string, InputValue>;
/** The new layout, with the parameters the steering has now and the ones it had. */
type Steered = { layout: MockLayout; writes: Record<string, string>; had: string[]; measure: Record<string, unknown> } | Refused;

/** The largest lock the mocked linkage reaches. */
const LARGEST_DEG = 52.4;
const DEG = Math.PI / 180;
/** What a steering writes: parameters, and the ends of its rods. */
const ROLES = ['angle', 'apart', 'arm', 'horn', 'lock', 'rack', 'rise', 'rod', 'travel', 'turn'];
const ENDS = ['arm_left', 'arm_right', 'rod_left', 'rod_right'];

const invalid = (field: string, message: string): Refused => ({ code: 'INVALID_INPUT', message, field });
const tenth = (value: number) => Math.round(value * 10) / 10;
const seen = ([forward, left]: Seen): Seen => [tenth(forward), tenth(left)];

/** The point of the skeleton's axis or point `id`, or `null` where there is none. */
function pointAt(id: InputValue | undefined, layout: MockLayout, parameters: ParameterView[]): Vec3 | null {
  const element = layout.skeleton[String(id)];
  const frame = element && frameOf(element.input, parameters);
  return frame && 'point' in frame ? frame.point : null;
}

/** Whether the element is an axis along Z. */
const isUpright = (id: InputValue | undefined, layout: MockLayout) => (layout.skeleton[String(id)]?.input.axis as Input | undefined)?.axis === 'Z';

/** How the steering of `input` comes out in the model as it is, or why it does not. */
function measured(name: string, input: Input, layout: MockLayout, parameters: ParameterView[]): SteeringMeasure | Refused {
  const pins = (input.kingpins ?? []) as string[];
  const [left, right, rear, at] = [pins[0], pins[1], input.rear, input.at].map((id) => pointAt(id, layout, parameters));
  const [one, other, axle, drive] = [left, right, rear, at];
  if (!one || !other) return invalid(one ? 'kingpins[1]' : 'kingpins[0]', `the skeleton has no "${pins[one ? 1 : 0]}"`);
  if (!axle) return invalid('rear', `the skeleton has no "${String(input.rear)}"`);
  if (!drive) return invalid('at', `the skeleton has no "${String(input.at)}"`);
  const size = (value: InputValue | undefined) => resolve(value, parameters);
  const lock = size(input.lock_deg);
  if (lock === null) return invalid('lock_deg', 'lock_deg does not evaluate');
  if (lock > LARGEST_DEG) return invalid('lock_deg', `no steering of these sizes turns its inner wheel by ${lock}°: the largest lock is ${LARGEST_DEG}°`);
  const [wide, wheelbase, share] = [Math.abs(one[1] - other[1]), Math.abs(one[0] - axle[0]), Number(input.ackermann_pct ?? 100) / 100];
  const outer = Math.atan(1 / (1 / Math.tan(lock * DEG) + (share * wide) / wheelbase)) / DEG;
  const lean = Math.atan((share * wide) / 2 / wheelbase) / DEG;
  const behind = Math.abs(one[0] - drive[0]);
  const rocker = isUpright(input.at, layout);
  const arm = behind * 0.8;
  const half = wide / 2;
  const apart = size(input.apart_mm) ?? 0;
  const straight: Seen = [-arm * Math.cos(lean * DEG), half - arm * Math.sin(lean * DEG)];
  const rod = rocker ? Math.hypot(behind + arm * 0.4 + straight[0], straight[1] - apart / 2) : (size(input.rod_mm) ?? 0);
  const turn = Number(input.turn_deg ?? 45);
  const wheel = (side: 1 | -1, turned: number): WheelSeen => {
    const angle = (lean + side * turned) * DEG;
    const hinge: Seen = [-arm * Math.cos(angle), side * (half - arm * Math.sin(angle))];
    const line = rocker ? -behind - arm * 0.4 : -behind;
    const inward = Math.sqrt(Math.max(0, rod ** 2 - (hinge[0] - line) ** 2));
    return {
      kingpin: [0, tenth(side * half)],
      turned_deg: tenth(turned),
      arm: seen(hinge),
      drive: seen([line, hinge[1] - side * inward]),
      about: seen([-wheelbase, side * half + wheelbase / Math.tan(turned * DEG)]),
    };
  };
  const wheels: [WheelSeen, WheelSeen] = [wheel(1, lock), wheel(-1, outer)];
  const centre = (wheels[0].about[1] + wheels[1].about[1]) / 2;
  const travel = arm * Math.sin(lock * DEG) * 0.8;
  const hasAxle = pointAt('front_axle', layout, parameters) !== null;
  const roles = ROLES.filter((role) => !(rocker ? ['rack', 'travel'] : ['apart']).includes(role) && (role !== 'rise' || hasAxle));
  return {
    drive: rocker ? 'rocker' : 'rack',
    lock_deg: lock,
    outer_deg: outer,
    off_deg: 0.4672,
    arm_mm: arm,
    arm_deg: lean,
    rod_mm: rod,
    ...(!rocker && { rack_mm: 2 * (straight[1] - Math.sqrt(Math.max(0, rod ** 2 - (straight[0] + behind) ** 2))), travel_mm: travel }),
    horn_mm: rocker ? arm * 0.4 : (size(input.horn_mm) ?? travel / Math.sin(turn * DEG)),
    turn_deg: turn,
    parameters: roles.map((role) => `${name}_${role}`),
    points: ENDS.map((role) => `${name}_${role}`),
    top_view: { wheels, pin: rocker ? seen([-behind, 0]) : null, rear: seen([-wheelbase, 0]), centre: seen([-wheelbase, centre]), radius_mm: tenth(Math.hypot(centre + half, wheelbase)) },
  };
}

/** The parameters a steering writes. The lock and the rod stay as they were typed. */
function written(name: string, input: Input, measure: SteeringMeasure, rise: number): Record<string, string> {
  const typed = (value: InputValue | undefined, unit: string) =>
    typeof value === 'object' && value !== null && 'expr' in value ? String((value as Input).expr) : typeof value === 'number' ? `${value} ${unit}` : null;
  const values: Record<string, string> = {
    angle: `${measure.arm_deg.toFixed(4)} deg`,
    apart: typed(input.apart_mm, 'mm') ?? '0 mm',
    arm: `${measure.arm_mm.toFixed(4)} mm`,
    horn: `${measure.horn_mm!.toFixed(4)} mm`,
    lock: typed(input.lock_deg, 'deg')!,
    rack: `${(measure.rack_mm ?? 0).toFixed(4)} mm`,
    rise: `${rise.toFixed(4)} mm`,
    rod: typed(input.rod_mm, 'mm') ?? `${measure.rod_mm.toFixed(4)} mm`,
    travel: `${(measure.travel_mm ?? 0).toFixed(4)} mm`,
    turn: `${measure.turn_deg} deg`,
  };
  return Object.fromEntries(measure.parameters.map((full) => [full, values[full.slice(name.length + 1)]!]));
}

/** `set_steering@1`: a steering comes, changes or goes. */
export function mockSetSteering(args: Input, layout: MockLayout, parameters: ParameterView[], at: string): Steered {
  const { name, intent, servo: _servo, ...input } = args;
  if (typeof name !== 'string' || !/^[a-z][a-z0-9_]*$/.test(name)) return invalid('name', 'a name is lower case letters, digits and _');
  const was = layout.steerings?.[name];
  const rest = Object.fromEntries(Object.entries(layout.skeleton).filter(([id]) => !was || !ENDS.some((end) => id === `${name}_${end}`)));
  const had = was ? parameters.map((p) => p.name).filter((id) => ROLES.some((role) => id === `${name}_${role}`)) : [];
  if (Object.keys(input).length === 0) {
    if (!was) return invalid('name', `there is no steering ${JSON.stringify(name)} to remove`);
    const { [name]: _gone, ...steerings } = layout.steerings!;
    return { layout: { ...layout, skeleton: rest, steerings }, writes: {}, had, measure: {} };
  }
  const measure = measured(name, input, layout, parameters);
  if ('code' in measure) return measure;
  const why: IntentView = { text: typeof intent === 'string' ? intent : 'A joint of the steering', author: 'user', at };
  const middle = pointAt((input.kingpins as string[])[0], layout, parameters)![0];
  const height = pointAt(input.at, layout, parameters)![2];
  const rise = height - (pointAt('front_axle', layout, parameters)?.[2] ?? height);
  const ends = measure.top_view.wheels.flatMap(({ arm, drive }, i) => [
    [`${name}_arm_${i === 0 ? 'left' : 'right'}`, arm] as const,
    [`${name}_rod_${i === 0 ? 'left' : 'right'}`, drive] as const,
  ]);
  const made = Object.fromEntries(ends.map(([id, [forward, left]]) => [id, { input: { point_mm: [middle + forward, left, height] }, intent: why }]));
  return {
    layout: { ...layout, skeleton: { ...rest, ...made }, steerings: { ...layout.steerings, [name]: input } },
    writes: written(name, input, measure, rise),
    had,
    measure: { ...measure },
  };
}

/** The steerings as the core shows them: each with the call that makes it and what it comes to now. */
export function mockSteerings(layout: MockLayout, parameters: ParameterView[]): SteeringView[] {
  return Object.entries(layout.steerings ?? {}).map(([name, input]) => {
    const measure = measured(name, input, layout, parameters);
    return { name, input: { name, ackermann_pct: 100, turn_deg: 45, ...input }, as_made: true, measure: 'code' in measure ? null : measure };
  });
}
