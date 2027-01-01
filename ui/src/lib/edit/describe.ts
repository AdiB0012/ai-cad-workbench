// A feature's inputs in plain words (F-107, F-900, NF-19): what each field
// is called, and what a value says where the panel shows it as text. The
// tools name both for the assistant, such as `at[0].at_mm`; the user reads
// "Position" and "X 10 mm, Y 5 mm". Names of faces, such as `floor.end`, stay
// as they are: they are what the user picks and types.
import type { InputValue } from '../core/types';
import { isMessageKey, locale, t, type MessageKey } from '../i18n/index.svelte';
import { featureName, readable } from '../names.svelte';
import { isExpr } from './fields';

const UNIT = /_(mm|deg)$/;

/** The steps of a field's path, without the places in its lists: `entities[2].rect.width_mm` is `entities`, `rect`, `width_mm`. */
const stepsOf = (path: string) => path.replace(/\[[^\]]*\]/g, '').split('.');

/**
 * The text that names a field, by its path in the inputs or in the part's
 * file, which leaves the units out. The longest end of the path that has a
 * name counts, so `on.offset_mm` differs from `offset_mm`.
 */
export function fieldKey(path: string): MessageKey | null {
  const steps = stepsOf(path);
  for (let from = 0; from < steps.length; from += 1) {
    const end = steps.slice(from).join('.');
    for (const key of [`property.${end}`, `field.${end}`, `property.${end}_mm`, `field.${end}_mm`, `property.${end}_deg`, `field.${end}_deg`]) {
      if (isMessageKey(key)) return key;
    }
  }
  return null;
}

/** The fields of the layout's elements and places, named as their form names them (F-111). */
const LAYOUT: [RegExp, MessageKey][] = [
  [/^plane\.offset(?:_mm)?$/, 'layout.offset'],
  [/^axis\.through(?:_mm)?\[/, 'layout.through'],
  [/^point_mm\[/, 'layout.at'],
  [/^offset(?:_mm)?\[/, 'layout.offset'],
  [/^turn(?:_deg)?\[/, 'layout.turn'],
  [/^range_(?:deg|mm)\[0\]$/, 'moving.lowest'],
  [/^range_(?:deg|mm)\[1\]$/, 'moving.highest'],
  [/^tilt_deg$/, 'moving.tiltsBy'],
];

/** The fields of a steering, named as its form names them (F-412). */
const STEERING: [RegExp, MessageKey][] = [
  [/^kingpins\[0\]$/, 'steering.left'],
  [/^kingpins(?:\[1\])?$/, 'steering.right'],
  [/^rear$/, 'steering.rear'],
  [/^balls(?:\[0\])?$/, 'steering.lower'],
  [/^balls\[1\]$/, 'steering.upper'],
  [/^lock_deg$/, 'steering.lock'],
  [/^servo$/, 'steering.servo'],
  [/^turn_deg$/, 'steering.turn'],
  [/^rod_mm$/, 'steering.rod'],
  [/^horn_mm$/, 'steering.horn'],
  [/^apart_mm$/, 'steering.apart'],
  [/^ackermann_pct$/, 'steering.ackermann'],
  [/^camber_deg$/, 'moving.angle.camber'],
  [/^toe_deg$/, 'moving.angle.toe'],
  [/^caster_deg$/, 'moving.angle.caster'],
  [/^kingpin_deg$/, 'moving.angle.kingpin'],
  [/^at$/, 'steering.at'],
];

/** A field of `set_steering`, such as "Left king pin"; null for any other. */
export function steeringPlace(path: string): string | null {
  const field = STEERING.find(([names]) => names.test(path))?.[1];
  return field ? t(field) : null;
}

/** A field of the layout, such as "At Y"; null for any other. */
export function layoutPlace(path: string): string | null {
  const field = LAYOUT.find(([names]) => names.test(path))?.[1];
  if (!field) return null;
  const axis = /^range_/.test(path) ? undefined : /\[([012])\]$/.exec(path)?.[1];
  return axis === undefined ? t(field) : t('layout.field', { field: t(field), axis: ['X', 'Y', 'Z'][Number(axis)]! });
}

/** What a field is called. One without a name, such as a later version's, has the words of its path. */
export function fieldLabel(path: string): string {
  const key = fieldKey(path);
  return key ? t(key) : readable((stepsOf(path).at(-1) ?? path).replace(UNIT, ''));
}

/** The unit of a field's plain numbers, as its name says: `mm`, `°` or none. */
export function fieldUnit(path: string): string {
  const unit = UNIT.exec(path)?.[1];
  return unit === 'deg' ? '°' : (unit ?? '');
}

/**
 * A field as a refusal names it: with the point of a list, counted from 1,
 * and the direction of a point's number, such as "Position 2, X". The
 * paths that `set_feature` answers with start at its own `set`.
 */
export function fieldPlace(path: string): string {
  const field = path.replace(/^set\./, '');
  const placed = layoutPlace(field);
  if (placed !== null) return placed;
  const point = /^at\[(\d+)\]\.|\.points(?:_mm)?\[(\d+)\]/.exec(field)?.slice(1).find((n) => n !== undefined);
  const along = /(?:^|\.)(?:(?:at|centre|from|to|through|leading_edge)(?:_mm)?|points(?:_mm)?\[\d+\])\[([012])\]$/.exec(field)?.[1];
  const name = fieldLabel(field) + (point === undefined ? '' : ` ${Number(point) + 1}`);
  return along === undefined ? name : `${name}, ${['X', 'Y', 'Z'][Number(along)]}`;
}

/** A number in the user's language, to the micrometre. */
function number(value: number): string {
  return new Intl.NumberFormat(locale(), { maximumFractionDigits: 3, useGrouping: false }).format(value);
}

/** A quantity with its unit; an expression as it was typed. */
function quantity(field: string, value: InputValue): string {
  if (isExpr(value)) return value.expr;
  if (typeof value !== 'number') return String(value);
  const unit = fieldUnit(field);
  return unit === 'mm' ? `${number(value)} mm` : `${number(value)}${unit}`;
}

/** Whether a value is a point of a sketch or a face: two lengths. */
const isPoint = (field: string, value: InputValue): value is [InputValue, InputValue] =>
  Array.isArray(value) && value.length === 2 && /_mm$/.test(field) && value.every((v) => typeof v === 'number' || isExpr(v));

const point = ([x, y]: [InputValue, InputValue]) => t('property.xy', { x: quantity('x_mm', x), y: quantity('y_mm', y) });

/** The fields that name a feature of the part. */
const FEATURES = ['profile', 'profiles', 'features', 'path', 'hole', 'sketch', 'component'];
/** The fields that name a face. */
const FACES = ['face', 'edge'];

/** The fields that take one of a few words, which the forms have names for. */
const CHOICES = ['kind', 'style', 'end', 'fit', 'use', 'operation', 'direction', 'align', 'sloped'];

/** A word that is typed or picked: a feature's name, a face, or what the forms call a choice. */
function word(field: string, value: string, part: string): string {
  const last = stepsOf(field).at(-1) ?? field;
  // The library's component goes by its id there; the panel says its name above.
  if (FACES.includes(last) || field === 'component') return value;
  if (value === 'through') return t('property.allThrough');
  if (FEATURES.includes(last)) return featureName(part, value);
  if (last === 'body' || last === 'tool') return readable(value);
  if (last === 'sketch_line') {
    const [sketch = '', ...line] = value.split('.');
    return t('property.lineOf', { line: readable(line.join(' ')), sketch: featureName(part, sketch) });
  }
  const own = `property.${last}.${value}`;
  if (isMessageKey(own)) return t(own);
  const option = [`option.${last}.${value}`, `option.${value}`].find(isMessageKey);
  return CHOICES.includes(last) && option ? t(option) : value;
}

/** A shape of a sketch in one line, such as "circle, Ø20 mm, centre X 0 mm, Y 0 mm". */
function shape(kind: string, of: Record<string, InputValue>, part: string): string | null {
  const at = (field: string) => describeOne(field, of[field] ?? null, part);
  const size = (field: string) => quantity(field, of[field] ?? null);
  const more = (field: string, key: MessageKey) => (of[field] === undefined || of[field] === 0 ? [] : [t(key, { value: size(field) })]);
  const text = (...parts: string[]) => parts.join(', ');
  switch (kind) {
    case 'line':
      return t('property.shape.line', { from: at('from_mm'), to: at('to_mm') });
    case 'arc':
      return t('property.shape.arc', { from: at('from_mm'), through: at('through_mm'), to: at('to_mm') });
    case 'point':
      return t('property.shape.point', { at: at('at_mm') });
    case 'circle': {
      const roof = of.roof === undefined ? [] : [describeOne('roof', of.roof, part)];
      return text(t('property.shape.circle', { d: size('d_mm') }), t('property.shape.centre', { at: at('centre_mm') }), ...roof);
    }
    case 'rect':
      return text(
        t('property.shape.rect', { length: size('length_mm'), width: size('width_mm') }),
        t('property.shape.centre', { at: at('centre_mm') }),
        ...more('corner_radius_mm', 'property.shape.corners'),
        ...more('angle_deg', 'property.shape.turned'),
      );
    case 'slot': {
      const width = t('property.shape.slot', { width: size('width_mm') });
      if (of.from_mm !== undefined) return text(width, t('property.shape.ends', { from: at('from_mm'), to: at('to_mm') }));
      return text(
        width,
        t('property.shape.between', { value: size('between_centres_mm') }),
        t('property.shape.centre', { at: at('centre_mm') }),
        ...more('angle_deg', 'property.shape.turned'),
      );
    }
    case 'polygon':
      return text(
        t('property.shape.polygon', { sides: size('sides') }),
        ...more('across_flats_mm', 'property.shape.flats'),
        ...more('across_corners_mm', 'property.shape.acrossCorners'),
        t('property.shape.centre', { at: at('centre_mm') }),
        ...more('angle_deg', 'property.shape.turned'),
      );
    case 'spline': {
      const points = Array.isArray(of.points_mm) ? of.points_mm : [];
      const count = { count: String(points.length) };
      if (of.closed === true) return t('property.shape.splineClosed', count);
      const ends = { from: describeOne('at_mm', points[0] ?? null, part), to: describeOne('at_mm', points.at(-1) ?? null, part) };
      return text(t('property.shape.spline', count), t('property.shape.ends', ends), ...(of.smooth === undefined ? [] : [t(`property.shape.smooth.${of.smooth as 'start' | 'end' | 'both'}`)]));
    }
    case 'drawing':
      return text(
        t('property.shape.drawing', { width: size('width_mm') }),
        t('property.shape.centre', { at: at('centre_mm') }),
        ...more('angle_deg', 'property.shape.turned'),
      );
    case 'wing':
      return text(
        // A parameter called "chord" says what it is by itself.
        t(/chord/i.test(size('chord_mm')) ? 'property.shape.wingBy' : 'property.shape.wing', { naca: String(of.naca), chord: size('chord_mm') }),
        t('property.shape.nose', { at: at('leading_edge_mm') }),
        ...more('angle_deg', 'property.shape.turned'),
        ...(of.flipped === true ? [t('property.shape.flipped')] : []),
        ...more('trailing_edge_mm', 'property.shape.tail'),
      );
    default:
      return null;
  }
}

const isRecord = (value: InputValue): value is Record<string, InputValue> => typeof value === 'object' && value !== null && !Array.isArray(value) && !isExpr(value);

/** A value that is made of several: a face, an edge, an axis, a point of a list or a shape of a sketch. */
function group(value: Record<string, InputValue>, part: string): string {
  const { id, reverse, expect, ...rest } = value;
  const [[kind, main] = ['', null]] = Object.entries(rest);
  const notes: string[] = [];
  let text: string | null = null;
  if (isRecord(main) && typeof id === 'string') {
    const drawn = shape(kind, main, part);
    if (drawn !== null) return `${readable(id)}: ${drawn}`;
  } else if (kind === 'plane' && typeof main === 'string') {
    text = main;
    if (rest.offset_mm !== undefined && rest.offset_mm !== 0) notes.push(t('property.away', { value: quantity('offset_mm', rest.offset_mm) }));
    if (isRecord(rest.tilt ?? null)) notes.push(describeOne('tilt', rest.tilt!, part));
  } else if (kind === 'component' && typeof main === 'string') {
    const where = featureName(part, main);
    if (rest.item === 'shaft') text = t('property.shaftOf', { component: where });
    else if (rest.item === 'middle') text = t('property.middleOf', { component: where });
    else if (typeof rest.item === 'string' && /^m\d+$/.test(rest.item)) text = t('property.holeOf', { hole: rest.item, component: where });
    else text = t('property.holesOf', { component: where });
  } else if (rest.about !== undefined && rest.angle_deg !== undefined) {
    text = t('property.tilted', { value: quantity('angle_deg', rest.angle_deg), axis: String(rest.about) });
    if (rest.hinge_mm !== undefined && rest.hinge_mm !== 0) notes.push(t('property.hingeAt', { value: quantity('hinge_mm', rest.hinge_mm) }));
  } else if (kind === 'at_mm' || kind === 'shape') {
    text = describeOne(kind, main, part);
    if (rest.toward_deg !== undefined) notes.push(t('property.toward', { value: quantity('toward_deg', rest.toward_deg) }));
    if (rest.sloped !== undefined) notes.push(t('property.oneSloped'));
  } else if (Object.keys(rest).length === 1) {
    text = describeOne(kind, main, part);
  }
  // Anything a later version adds shows its fields, never as the file writes them.
  text ??= Object.entries(rest)
    .map(([field, inner]) => `${fieldLabel(field)}: ${describeOne(field, inner, part)}`)
    .join(', ');
  if (expect === 'all') notes.push(t('property.allPieces'));
  if (reverse === true) notes.push(t('property.reversed'));
  return [text, ...notes].join(', ');
}

/** A field's value in one line. */
export function describeOne(field: string, value: InputValue, part: string): string {
  if (value === null || value === undefined) return '–';
  if (typeof value === 'boolean') return t(value ? 'property.yes' : 'property.no');
  if (typeof value === 'number' || isExpr(value)) return quantity(field, value);
  if (typeof value === 'string') return word(field, value, part);
  if (!Array.isArray(value)) return group(value, part);
  if (isPoint(field, value)) return point(value);
  const items = value.map((item) => describeOne(field, item, part));
  return stepsOf(field).at(-1) === 'edge' && items.length === 2 ? t('property.edgeOf', { a: items[0]!, b: items[1]! }) : items.join(', ');
}

/** A field's value as the panel shows it, one line for each thing a list holds. */
export function describe(field: string, value: InputValue, part: string): string[] {
  const listed = Array.isArray(value) && !isPoint(field, value) && stepsOf(field).at(-1) !== 'edge';
  return listed ? value.map((item) => describeOne(field, item, part)) : [describeOne(field, value, part)];
}
