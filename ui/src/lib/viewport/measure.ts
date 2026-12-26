// Measuring in the viewport (F-109). The numbers come from the core's
// `measure@1`, which the geometry worker runs on the kernel's shapes, never
// from the mesh: the window only picks faces and edges and names them. A
// line around a cut has no name: `measure_cut@1` takes the face it lies on
// and the plane, and the worker cuts the face itself.
import type { EditResult, Vec3 } from '../core';
import type { MessageKey } from '../i18n/index.svelte';
import { partName } from '../names.svelte';
import { reasonText } from '../refusal';

/** A face reference as `measure@1` takes it (Appendix B, 5). */
export interface FaceRef {
  face: string;
  expect?: 'all';
}

/** An edge reference: the names of the two faces it lies between. */
export interface EdgeRef {
  edge: [string, string];
}

/** A line around a cut: the face it lies on, and a point of the plane next to it, where the part is measured. */
export interface CutRef extends FaceRef {
  cut: { at_mm: Vec3; normal_unit: Vec3 };
}

/** One picked face or edge, or line of a cut: its part and the reference that names it, or `null` when none can. */
export interface Picked<Ref = FaceRef | EdgeRef | CutRef> {
  part: string;
  /** The place it was picked at, in Assemble mode: the part is measured where it stands there. */
  place?: string | null;
  /** Whether the view shows parts at their places and this one has none yet. */
  unplaced?: boolean;
  /**
   * Whether the view shows the part turned otherwise than it is measured, as
   * on its plate in Print prep: X, Y and Z would then not be the view's.
   */
  turned?: boolean;
  ref: Ref | null;
}

/** One line of the result: a message and its values, or why it failed. */
export interface Line {
  key: MessageKey;
  params: Record<string, string>;
  /** The value with its unit, to be copied. A length and an angle can go into an expression as they are. */
  copy?: string;
  /** Not a value: it says what the values are about, or why there are none. */
  tone?: 'note' | 'failed';
}

/**
 * The reference for face `face` of a body whose faces carry `names`: a
 * name only that face carries, or else its first name with `expect: all`,
 * which measures every face of that name together. `null` for a face
 * with no name.
 */
export function refFor(names: string[][], face: number): FaceRef | null {
  const own = names[face] ?? [];
  const counts = new Map<string, number>();
  for (const list of names) {
    for (const name of new Set(list)) {
      counts.set(name, (counts.get(name) ?? 0) + 1);
    }
  }
  const unique = own.find((name) => counts.get(name) === 1);
  if (unique) {
    return { face: unique };
  }
  const first = own[0];
  return first ? { face: first, expect: 'all' } : null;
}

/**
 * The reference for the edge between the faces `between` of a body whose
 * faces carry `names`. Each face goes by a name only it carries, since an
 * edge reference takes no `expect` (Appendix B, 5.2); `null` when one has
 * none.
 */
export function refForEdge(names: string[][], [one, other]: [number, number]): EdgeRef | null {
  const [a, b] = [refFor(names, one), refFor(names, other)];
  return one !== other && a && b && !a.expect && !b.expect ? { edge: [a.face, b.face] } : null;
}

/** A length as the window shows it: to 0.01 mm (NF-21). */
const shown = (value: number) => value.toFixed(2);

/** Units as they are copied: those of a length and an angle are an expression's (F-102). */
const UNITS = { mm: ' mm', mm2: ' mm²', deg: ' deg' } as const;

/** The line of one value: its message has the unit, which the copy needs too. */
function line(key: MessageKey, value: number, unit: keyof typeof UNITS = 'mm', params: Record<string, string> = {}): Line {
  return { key, params: { ...params, value: shown(value) }, copy: `${shown(value)}${UNITS[unit]}` };
}

/** The lines of what lies along X, Y and Z. */
const along = (sizes: number[]) => sizes.map((mm, i) => line('viewport.measureAlong', mm, 'mm', { axis: 'XYZ'[i]! }));

/** What the core measured, by the fields of `measure@1`. */
type Measured = Record<string, unknown>;

/**
 * Asks for one quantity of the picks. `null` when the picks have no such
 * thing, as a flat face has no radius. Anything else that goes wrong ends
 * the measuring: it would go wrong again.
 */
type Ask = (what: string, ofParts?: boolean) => Promise<Measured | null>;

/** Why nothing more is measured. */
class Stopped extends Error {
  constructor(readonly line: Line) {
    super(line.key);
  }
}

/** The steps for one face or edge, or between two. Each gives the lines it adds. */
type Steps = AsyncGenerator<Line[]>;

/**
 * One face. A hole or a pin gives its diameter with its depth or its
 * length; what goes round by half or less, such as a fillet, its radius.
 */
async function* ofFace(ask: Ask): Steps {
  const round = await ask('radius');
  if (round) {
    const whole = await ask('diameter');
    yield whole ? across(whole) : [line('viewport.measureRadius', round.radius_mm as number)];
  }
  const area = await ask('area');
  if (area) yield [line('viewport.measureArea', area.area_mm2 as number, 'mm2')];
}

/** One edge, or a line of a cut: its length, and how wide it is when it is round. A slanted one gives its size along X, Y and Z. */
async function* ofEdge(ask: Ask, turned: boolean): Steps {
  const length = await ask('length');
  if (length) yield [line('viewport.measureLength', length.length_mm as number)];
  const round = await ask('radius');
  if (round) {
    const whole = await ask('diameter');
    yield whole ? across(whole) : [line('viewport.measureRadius', round.radius_mm as number)];
  } else if (!turned) {
    const box = (await ask('bbox'))?.bbox_mm as { size: number[] } | undefined;
    if (box && box.size.filter((mm) => mm >= 0.005).length > 1) yield along(box.size);
  }
}

/** The lines of `diameter`: also how deep a hole goes, or how long a pin is. */
function across({ diameter_mm, depth_mm, length_mm }: Measured): Line[] {
  return [
    line('viewport.measureDiameter', diameter_mm as number),
    ...(typeof depth_mm === 'number' ? [line('viewport.measureDepth', depth_mm)] : []),
    ...(typeof length_mm === 'number' ? [line('viewport.measureLength', length_mm)] : []),
  ];
}

/**
 * Two faces or edges. The distance between two axes comes first, since that
 * is what a drawing gives for two holes, and what lies between their walls
 * is another number. The gap between two whole parts comes last: it can
 * take a moment.
 */
async function* between(ask: Ask, turned: boolean, ofTwo: boolean): Steps {
  const axes = await ask('axis_distance');
  if (axes) {
    yield [line('viewport.measureCentres', axes.distance_mm as number), ...(turned ? [] : along(axes.along_mm as number[]))];
  }
  const nearest = await ask('distance');
  if (nearest) yield [line('viewport.measureDistance', nearest.distance_mm as number)];
  const angle = await ask('angle');
  if (angle) yield [line('viewport.measureAngle', angle.angle_deg as number, 'deg')];
  if (ofTwo) {
    const gap = (await ask('distance', true))?.distance_mm as number | undefined;
    if (gap !== undefined) yield [line(gap === 0 ? 'viewport.measureTouch' : 'viewport.measureGap', gap)];
  }
}

/**
 * What the core measures on the picks: on one face or edge, or between two,
 * which may be of two parts. `read` runs `measure@1`, or `measure_cut@1`
 * where one of them is a line of a cut. The lines so far go
 * to `show` as they come in, and once it answers `false` nothing more is
 * asked. A measurement the picks cannot give is left out; any other refusal
 * says why.
 *
 * A pick at a place is measured where the part stands there (F-111). Two
 * parts that show as modeled are measured as modeled, and a line says so.
 */
export async function measure(
  picks: Picked[],
  read: (input: unknown, tool: 'measure' | 'measure_cut') => Promise<EditResult | null>,
  show: (lines: Line[]) => boolean = () => true,
): Promise<Line[]> {
  const [first, second] = picks;
  if (!first) {
    return [];
  }
  if (picks.some((p) => p.ref === null)) {
    return [{ key: 'viewport.measureNoName', params: {}, tone: 'failed' }];
  }
  const at = first.place ?? null;
  const there = second?.place ?? null;
  const otherPart = second !== undefined && second.part !== first.part;
  const ofTwo = otherPart || (second !== undefined && there !== at);
  const onCut = picks.some((p) => p.ref && 'cut' in p.ref);
  const about = {
    part: first.part,
    ...(at === null ? {} : { place: at }),
    ...(otherPart ? { to_part: second.part } : {}),
    ...(ofTwo && there !== null ? { to_place: there } : {}),
  };
  const ask: Ask = async (what, ofParts = false) => {
    const answer = await read({ ...about, what, ...(ofParts ? {} : { refs: picks.map((p) => p.ref) }) }, onCut ? 'measure_cut' : 'measure');
    if (!answer) throw new Stopped({ key: 'viewport.measureNoAnswer', params: {}, tone: 'failed' });
    if (answer.ok) return answer.measure;
    // Every pair has a distance and every face an area, so a refusal of those has a reason to show.
    if (answer.error?.code === 'INVALID_INPUT' && !['distance', 'area', 'length'].includes(what)) return null;
    throw new Stopped({ key: 'viewport.measureFailed', params: { reason: answer.error ? reasonText(answer.error) : '' }, tone: 'failed' });
  };
  const turned = picks.some((p) => p.turned);
  // On a cut the user looks at one place: the gap between the whole parts may be anywhere.
  const steps = second ? between(ask, turned, ofTwo && !onCut) : 'edge' in first.ref! || onCut ? ofEdge(ask, turned) : ofFace(ask);
  const lines = ofTwo ? asModeled(first, second) : [];
  try {
    for await (const more of steps) {
      lines.push(...more);
      if (!show([...lines])) break;
    }
  } catch (err) {
    if (!(err instanceof Stopped)) throw err;
    lines.push(err.line);
  }
  return lines;
}

/** Says which of two parts were measured as modeled rather than where they stand. */
function asModeled(first: Picked, second: Picked): Line[] {
  const loose = [first, second].filter((p) => p.unplaced);
  if (loose.length > 0) return loose.map(({ part }) => ({ key: 'viewport.measureNoPlace', params: { part: partName(part) }, tone: 'note' }));
  return (first.place ?? null) === null ? [{ key: 'viewport.measureAsModeled', params: {}, tone: 'note' }] : [];
}
