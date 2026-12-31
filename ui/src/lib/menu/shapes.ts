// The shape form of the Design tool bar (F-107, F-902; docs/architecture.md,
// "Design tool bar"): a flat shape on a base plane or on a face of the part,
// and the extrusion or the cut that follows it. No schema can ask for a
// sketch's entities, so this form is its own. What it makes are the calls
// the AI makes for the same shape: `add_sketch`, then `add_extrude`
// (AC-23). It works nothing out: a size it holds is one the user typed.
import type { EditCall, FeatureView, InputValue, PartView } from '../core/types';
import { AXES_IN, type BASE_PLANES, quantityValue } from '../edit/fields';
import { freePartName, readable, tidied } from '../names.svelte';
import type { Reference } from './forms';

/** The shapes the form offers, in its order. A rounded one is a rectangle that asks for its corner radius. */
export const SHAPES = ['rect', 'rounded', 'circle', 'slot', 'polygon', 'wing'] as const;
export type Shape = (typeof SHAPES)[number];

export { BASE_PLANES } from '../edit/fields';

/** What follows the shape. `sketch` leaves it as it is, for a later revolve or loft. */
export type Then = 'extrude' | 'cut' | 'sketch';

/** The sizes a shape can have, by their fields in `add_sketch`. A polygon has one of the last two. */
export type SizeField = 'length_mm' | 'width_mm' | 'corner_radius_mm' | 'd_mm' | 'between_centres_mm' | 'sides' | 'chord_mm';
export type Across = 'across_flats_mm' | 'across_corners_mm';

/** How a slot is given: around its centre by its length, or by the middles of its two round ends. */
export const RUNS = ['around', 'between'] as const;
export type Run = (typeof RUNS)[number];

/** The points a shape can stand at, by their fields in `add_sketch`. */
export type PointField = 'centre_mm' | 'from_mm' | 'to_mm' | 'leading_edge_mm';

const SIZES: Record<Shape, readonly SizeField[]> = {
  rect: ['length_mm', 'width_mm'],
  rounded: ['length_mm', 'width_mm', 'corner_radius_mm'],
  circle: ['d_mm'],
  slot: ['between_centres_mm', 'width_mm'],
  polygon: ['sides'],
  wing: ['chord_mm'],
};

/** The sizes the shape is asked for. A polygon's width comes after its sides, a slot between two points is as long as they are apart, and a wing has the thickness its profile gives it. */
export function sizesOf({ shape, run }: Pick<ShapeValues, 'shape' | 'run'>): readonly SizeField[] {
  return shape === 'slot' && run === 'between' ? ['width_mm'] : SIZES[shape];
}

/** The points the shape is asked for. */
export function pointsOf({ shape, run }: Pick<ShapeValues, 'shape' | 'run'>): readonly PointField[] {
  if (shape === 'wing') return ['leading_edge_mm'];
  return shape === 'slot' && run === 'between' ? ['from_mm', 'to_mm'] : ['centre_mm'];
}

/** Whether the shape can be turned: a circle looks the same turned, and a slot between two points runs from one to the other. */
export function turns(values: Pick<ShapeValues, 'shape' | 'run'>): boolean {
  return values.shape !== 'circle' && pointsOf(values).length === 1;
}

/** What the form holds, as the user typed it. */
export interface ShapeValues extends Record<SizeField, string>, Record<PointField, [string, string]> {
  /** A base plane, or the face picked in the view. */
  on: (typeof BASE_PLANES)[number] | 'face';
  offset_mm: string;
  /** How far the base plane is tilted, about which of the axes in it, and where that hinge crosses the other one. */
  tilt_deg: string;
  about: string;
  hinge_mm: string;
  shape: Shape;
  /** A polygon's width, and what it is measured across. */
  polygon_mm: string;
  across: Across;
  /** How a slot is given. */
  run: Run;
  /** The number of a wing's profile, whether it lies upside down, and how thick its tail is: as thin as it prints while empty. */
  naca: string;
  flipped: boolean;
  trailing_edge_mm: string;
  angle_deg: string;
  then: Then;
  /** How high an extrusion is or how deep a cut. */
  distance_mm: string;
  /** Whether a cut goes through the whole body. */
  through: boolean;
  direction: 'normal' | 'reverse' | 'symmetric';
  id: string;
  intent: string;
}

/** Where the shape goes. */
export interface ShapeTarget {
  part: string;
  /** The body it joins or cuts, or `null` when the part has none yet. */
  body: string | null;
  /** The picked face, or `null` without one. */
  face: Reference | null;
}

/** The body a feature works on when it names none (Appendix B, 4). */
const MAIN_BODY = 'main';

/** The sketch's one shape, which names the faces made from it, such as `plate.side[outline]`. */
const ENTITY = 'outline';

/** What the form calls what it makes, before a number. */
function baseName(then: Then, body: string | null): string {
  if (then === 'sketch') return 'sketch';
  if (then === 'cut') return 'pocket';
  return body === null ? 'body' : 'boss';
}

/** The sketch of the extrusion `id`. A sketch alone has the name itself. */
function sketchOf(id: string, then: Then): string {
  return then === 'sketch' ? id : `${id}_sketch`;
}

/** The first name of its kind that neither a feature nor its sketch has yet, such as `pocket_1`. */
export function freeName(then: Then, body: string | null, features: FeatureView[]): string {
  const used = new Set(features.map((f) => f.id));
  const base = baseName(then, body);
  let n = 1;
  while (used.has(`${base}_${n}`) || used.has(sketchOf(`${base}_${n}`, then))) n += 1;
  return `${base}_${n}`;
}

/** What may follow the shape: a part without a body has nothing to cut. */
export function nextSteps(body: string | null): Then[] {
  return body === null ? ['extrude', 'sketch'] : ['extrude', 'cut', 'sketch'];
}

/**
 * What the form starts with, and what a field has that the user has not
 * touched. The shape stands on the picked face, or on the bottom plane in a
 * part without a body. No size has a value of its own, and only the centre and
 * a wing's nose are places that have one. `reason` is why the
 * feature exists until the user says better.
 */
export function startShape(typed: Partial<ShapeValues>, target: ShapeTarget, features: FeatureView[], reason: (shape: Shape) => string): ShapeValues {
  const shape = typed.shape ?? 'rect';
  const asked = typed.then ?? 'extrude';
  const then = nextSteps(target.body).includes(asked) ? asked : 'extrude';
  const on = typed.on ?? (target.face !== null || target.body !== null ? 'face' : 'XY');
  const axes = on === 'face' ? [] : AXES_IN[on];
  return {
    offset_mm: '',
    tilt_deg: '',
    hinge_mm: '',
    length_mm: '',
    width_mm: '',
    corner_radius_mm: '',
    d_mm: '',
    between_centres_mm: '',
    sides: '',
    chord_mm: '',
    polygon_mm: '',
    across: 'across_flats_mm',
    run: 'around',
    naca: '',
    flipped: false,
    trailing_edge_mm: '',
    centre_mm: ['0', '0'],
    leading_edge_mm: ['0', '0'],
    from_mm: ['', ''],
    to_mm: ['', ''],
    angle_deg: '',
    distance_mm: '',
    through: false,
    direction: 'normal',
    id: freeName(then, target.body, features),
    intent: reason(shape),
    ...typed,
    on,
    // An axis of the plane chosen before does not lie in every other one.
    about: axes.find((axis) => axis === typed.about) ?? axes[0] ?? '',
    shape,
    then,
  };
}

/** The entity the fields describe, as `add_sketch` takes it, or `null` while a size or a point is empty. */
function entityOf(values: ShapeValues, quantity: (text: string) => InputValue | null): Record<string, InputValue> | null {
  const shape: Record<string, InputValue> = {};
  if (values.shape === 'wing') {
    // The number is a name: 0012 is another profile than 12.
    const naca = values.naca.trim();
    if (naca === '') return null;
    shape.naca = naca;
  }
  for (const field of pointsOf(values)) {
    const [x, y] = values[field].map(quantity);
    if (x == null || y == null) return null;
    shape[field] = [x, y];
  }
  const asked: [string, string][] = sizesOf(values).map((field) => [field, values[field]]);
  if (values.shape === 'polygon') asked.push([values.across, values.polygon_mm]);
  for (const [field, text] of asked) {
    const size = quantity(text);
    if (size === null) return null;
    shape[field] = size;
  }
  const angle = quantity(values.angle_deg);
  if (angle !== null && turns(values)) shape.angle_deg = angle;
  if (values.shape === 'wing') {
    if (values.flipped) shape.flipped = true;
    const tail = quantity(values.trailing_edge_mm);
    if (tail !== null) shape.trailing_edge_mm = tail;
  }
  return { id: ENTITY, [values.shape === 'rounded' ? 'rect' : values.shape]: shape };
}

/** The base plane the shape lies on, moved and tilted as far as the user said. */
function basePlane(values: ShapeValues, quantity: (text: string) => InputValue | null): InputValue {
  const [offset, angle, hinge] = [values.offset_mm, values.tilt_deg, values.hinge_mm].map(quantity) as [InputValue, InputValue, InputValue];
  const tilt = { about: values.about, angle_deg: angle, ...(hinge === null ? {} : { hinge_mm: hinge }) };
  return { plane: values.on, ...(offset === null ? {} : { offset_mm: offset }), ...(angle === null ? {} : { tilt }) };
}

/**
 * The calls that make the shape and what follows it, with `parameters` the
 * names an expression may use, or `null` while something they need is
 * missing. A sketch on a face looks out of the part, so an extrusion runs
 * forward from it and a cut backward.
 */
export function shapeCalls(values: ShapeValues, target: ShapeTarget, parameters: string[]): EditCall[] | null {
  const quantity = (text: string) => (text.trim() === '' ? null : quantityValue(text.trim(), parameters));
  const [id, intent] = [values.id.trim(), values.intent.trim()];
  const entity = entityOf(values, quantity);
  const onFace = values.on === 'face';
  if (!entity || id === '' || intent === '' || (onFace && target.face === null)) return null;

  const { part, body, face } = target;
  const on = onFace ? (face as InputValue) : basePlane(values, quantity);
  const sketch = sketchOf(id, values.then);
  const ofBody = body === null || body === MAIN_BODY ? {} : { body };
  const calls: EditCall[] = [{ tool: 'add_sketch', input: { part, id: sketch, intent, ...ofBody, on, entities: [entity] } }];
  if (values.then === 'sketch') return calls;

  const cuts = values.then === 'cut';
  const distance = cuts && values.through ? 'through' : quantity(values.distance_mm);
  if (distance === null) return null;
  const direction = onFace ? (cuts ? 'reverse' : 'normal') : values.direction;
  calls.push({
    tool: 'add_extrude',
    input: {
      part,
      id,
      intent,
      ...ofBody,
      profile: sketch,
      distance_mm: distance,
      operation: cuts ? 'cut' : body === null ? 'new' : 'add',
      // Forward is what leaving it out means.
      ...(direction === 'normal' ? {} : { direction }),
    },
  });
  return calls;
}

/** The letters whose usual spelling without a mark is two letters. */
const SPELLED: Record<string, string> = { ä: 'ae', ö: 'oe', ü: 'ue', ß: 'ss', æ: 'ae', ø: 'oe', å: 'aa' };

/**
 * The id a part gets for the name the user typed: ids name files and faces,
 * so they are lower-case letters, digits and `_` (Appendix B, 1). Empty
 * when the name has no letter or digit.
 */
export function partId(name: string): string {
  const plain = name
    .trim()
    .toLowerCase()
    .normalize('NFC')
    .replace(/[äöüßæøå]/g, (letter) => SPELLED[letter]!)
    .normalize('NFKD')
    .replace(/\p{M}/gu, '')
    .replace(/[^a-z0-9]+/g, '_')
    .replace(/^_+|_+$/g, '');
  return /^[0-9]/.test(plain) ? `part_${plain}` : plain;
}

/** The longest id a new part gets, with room for a number behind it. */
const LONGEST_ID = 56;

/**
 * What `create_part` takes for the name the user typed: a free id made from
 * it, and the name itself where the id does not read so (D-03). `part` is
 * empty while nothing is typed. `longest` leaves room for what is named
 * after the id.
 */
export function newPart(typed: string, parts: readonly { id: string }[], longest = LONGEST_ID): { part: string; name?: string } {
  const name = tidied(typed);
  if (name === '') return { part: '' };
  // A name in another script has no letter an id takes.
  const wanted = partId(name).slice(0, longest).replace(/_$/, '') || 'part';
  let part = wanted;
  for (let n = 2; parts.some((p) => p.id === part); n += 1) part = `${wanted}_${n}`;
  return part === name || readable(part) === name ? { part } : { part, name };
}

/** A new part that a form names itself, such as one that holds a file: `wanted`, or `wanted 2` beside one that is called so. */
export function partCalled(wanted: string, parts: PartView[]): { called: string; part: string; made: EditCall } {
  const called = freePartName(wanted, parts);
  const input = newPart(called, parts);
  return { called, part: input.part, made: { tool: 'create_part', input } };
}
