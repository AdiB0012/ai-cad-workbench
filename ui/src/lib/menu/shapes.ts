// The shape form of the Design tool bar (F-107, F-902; docs/architecture.md,
// "Design tool bar"): a flat shape on a base plane or on a face of the part,
// and the extrusion or the cut that follows it. No schema can ask for a
// sketch's entities, so this form is its own. What it makes are the calls
// the AI makes for the same shape: `add_sketch`, then `add_extrude`
// (AC-23). It works nothing out: a size it holds is one the user typed.
import type { EditCall, FeatureView, InputValue, PartView } from '../core/types';
import { quantityValue } from '../edit/fields';
import { readable, tidied } from '../names.svelte';
import type { Reference } from './forms';

/** The shapes the form offers, in its order. A rounded one is a rectangle that asks for its corner radius. */
export const SHAPES = ['rect', 'rounded', 'circle', 'slot', 'polygon'] as const;
export type Shape = (typeof SHAPES)[number];

export const BASE_PLANES = ['XY', 'XZ', 'YZ'] as const;

/** What follows the shape. `sketch` leaves it as it is, for a later revolve or loft. */
export type Then = 'extrude' | 'cut' | 'sketch';

/** The sizes a shape can have, by their fields in `add_sketch`. A polygon has one of the last two. */
export type SizeField = 'length_mm' | 'width_mm' | 'corner_radius_mm' | 'd_mm' | 'between_centres_mm' | 'sides';
export type Across = 'across_flats_mm' | 'across_corners_mm';

/** What each shape is asked for. A polygon's width comes after its sides. */
export const SIZES: Record<Shape, readonly SizeField[]> = {
  rect: ['length_mm', 'width_mm'],
  rounded: ['length_mm', 'width_mm', 'corner_radius_mm'],
  circle: ['d_mm'],
  slot: ['between_centres_mm', 'width_mm'],
  polygon: ['sides'],
};

/** What the form holds, as the user typed it. */
export interface ShapeValues extends Record<SizeField, string> {
  /** A base plane, or the face picked in the view. */
  on: (typeof BASE_PLANES)[number] | 'face';
  offset_mm: string;
  shape: Shape;
  /** A polygon's width, and what it is measured across. */
  polygon_mm: string;
  across: Across;
  centre_mm: [string, string];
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
 * part without a body. No size has a value of its own. `reason` is why the
 * feature exists until the user says better.
 */
export function startShape(typed: Partial<ShapeValues>, target: ShapeTarget, features: FeatureView[], reason: (shape: Shape) => string): ShapeValues {
  const shape = typed.shape ?? 'rect';
  const asked = typed.then ?? 'extrude';
  const then = nextSteps(target.body).includes(asked) ? asked : 'extrude';
  return {
    on: target.face !== null || target.body !== null ? 'face' : 'XY',
    offset_mm: '',
    length_mm: '',
    width_mm: '',
    corner_radius_mm: '',
    d_mm: '',
    between_centres_mm: '',
    sides: '',
    polygon_mm: '',
    across: 'across_flats_mm',
    centre_mm: ['0', '0'],
    angle_deg: '',
    distance_mm: '',
    through: false,
    direction: 'normal',
    id: freeName(then, target.body, features),
    intent: reason(shape),
    ...typed,
    shape,
    then,
  };
}

/** The entity the fields describe, as `add_sketch` takes it, or `null` while a size is empty. */
function entityOf(values: ShapeValues, quantity: (text: string) => InputValue | null): Record<string, InputValue> | null {
  const [x, y] = values.centre_mm.map(quantity);
  if (x == null || y == null) return null;
  const shape: Record<string, InputValue> = { centre_mm: [x, y] };
  const asked: [string, string][] = SIZES[values.shape].map((field) => [field, values[field]]);
  if (values.shape === 'polygon') asked.push([values.across, values.polygon_mm]);
  for (const [field, text] of asked) {
    const size = quantity(text);
    if (size === null) return null;
    shape[field] = size;
  }
  const angle = quantity(values.angle_deg);
  // A circle looks the same turned.
  if (angle !== null && values.shape !== 'circle') shape.angle_deg = angle;
  return { id: ENTITY, [values.shape === 'rounded' ? 'rect' : values.shape]: shape };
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
  const offset = quantity(values.offset_mm);
  const on: InputValue = onFace ? (face as InputValue) : { plane: values.on, ...(offset === null ? {} : { offset_mm: offset }) };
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
 * empty while nothing is typed.
 */
export function newPart(typed: string, parts: readonly PartView[]): { part: string; name?: string } {
  const name = tidied(typed);
  if (name === '') return { part: '' };
  // A name in another script has no letter an id takes.
  const wanted = partId(name).slice(0, LONGEST_ID).replace(/_$/, '') || 'part';
  let part = wanted;
  for (let n = 2; parts.some((p) => p.id === part); n += 1) part = `${wanted}_${n}`;
  return part === name || readable(part) === name ? { part } : { part, name };
}
