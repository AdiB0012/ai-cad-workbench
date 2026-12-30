// The forms of the Design tool bar's Import (F-700, F-704, F-709, F-103;
// docs/architecture.md, "Files brought in"): what the user types about a
// file, and the calls that bring it in. Only the user makes them, since a
// file, its source and its license are the user's to give. The core works
// out every place and size; the window only turns a distance typed in
// centimetres, metres or inches into millimetres.
import type { BasePlane, Blueprint, BlueprintView, EditCall, FeatureView, ImportsView, InputValue, PartView, PickedFile, ReferenceFile } from '../core/types';
import { numberIn } from '../component-form';
import { quantityValue } from '../edit/fields';
import { t } from '../i18n/index.svelte';
import type { StandardView } from '../viewport/views';
import type { Reference } from './forms';
import { partId } from './shapes';

/** The endings the file picker offers, as `EXTENSIONS` of the core has them, for people. */
export const KINDS = 'STEP, STL, 3MF, OBJ, SVG, DXF, PNG, JPEG, WebP';

/** What one unit of an STL or OBJ file, or of a typed distance, is in millimetres. */
export const UNITS = { mm: 1, cm: 10, m: 1000, inch: 25.4 } as const;
export type Unit = keyof typeof UNITS;
export const UNIT_NAMES = Object.keys(UNITS) as Unit[];

/** What the user says of where a file comes from (F-709). */
export interface Origin {
  source: string;
  license: string;
  /** Whether the license lets the user pass the file on. */
  may_share: boolean;
}

/** The longest name, source or license the core takes. */
export const TEXT_CHARS = 300;

/** What is known of the file already, or nothing yet: then it stays on this computer until the user says that it may be passed on. */
export function originOf(known: Pick<ReferenceFile, 'source' | 'license' | 'may_share'> | undefined): Origin {
  return { source: known?.source ?? '', license: known?.license ?? '', may_share: known?.may_share ?? false };
}

/** The call that keeps what is known of a file, or `null` when the project has all of it already. */
export function keepCall({ file, name, bytes, size_px }: Pick<PickedFile, 'file' | 'name' | 'bytes' | 'size_px'>, origin: Origin, known: ReferenceFile | undefined): EditCall | null {
  const [source, license] = [origin.source.trim(), origin.license.trim()];
  if (known && (known.source ?? '') === source && (known.license ?? '') === license && known.may_share === origin.may_share) return null;
  return {
    tool: 'keep_reference',
    input: {
      file,
      // The name it came with first stays.
      name: known?.name ?? name,
      bytes,
      ...(size_px && { size_px }),
      ...(source && { source }),
      ...(license && { license }),
      may_share: origin.may_share,
    },
  };
}

/** The scale typed as `1 : text`, or `null` where it is none the core takes. */
export function scaleIn(text: string): number | null {
  const value = numberIn(text);
  return value !== null && value >= 0.01 && value <= 1000 ? value : null;
}

/** What there is to say about a typed scale: what it can be, or nothing. */
export function scaleHint(text: string): string {
  return scaleIn(text) === null && text.trim() !== '' ? t('reference.scaleWrong') : '';
}

/**
 * Whether another scale moves something there is, but for the blueprint `but`:
 * a size that follows it, or a file at full size. Then it is the project's,
 * and is set in its own form.
 */
export function scaleIsShared(imports: ImportsView, parts: readonly PartView[], but: string | null = null): boolean {
  return (
    imports.followed ||
    imports.blueprints.some((b) => b.blueprint.full_size && b.id !== but) ||
    parts.some((p) => p.features.some((f) => f.inputs.full_size === true))
  );
}

/** A number as a field shows it, without what a double adds at its end. */
export const asText = (value: number): string => String(Number(value.toFixed(6)));

/** The first id of its kind that is not taken, such as `reference_1`. */
export function freeId(base: string, used: readonly string[]): string {
  let n = 1;
  while (used.includes(`${base}_${n}`)) n += 1;
  return `${base}_${n}`;
}

// ------------------------------------------------------------------ models

/** The axes of a file that may point up, the usual one first. */
export const UPS = ['+Z', '-Z', '+Y', '-Y', '+X', '-X'] as const;
export type Up = (typeof UPS)[number];

/** What the import form holds, as the user typed it. */
export interface ImportValues extends Origin {
  /** What one unit of an STL or OBJ file is. */
  unit: Unit;
  /** Whether the file is as large as the real thing, so the project's scale makes it smaller. */
  full_size: boolean;
  /** How large the project is beside it: `7` for 1:7. */
  one_to: string;
  on: BasePlane | 'face';
  offset_mm: string;
  up: Up;
  /** What of the file lies at `at_mm`: the middle of its underside, or its own origin. */
  origin: 'base' | 'file';
  at_mm: [string, string];
  turn_deg: string;
  id: string;
  intent: string;
}

/** The part the file goes into: one there is, or the call that makes it. */
export interface ImportTarget {
  part: string;
  /** The new part's `create_part`, or `null` for one there is. */
  made: EditCall | null;
  /** The face picked on it, or `null`. */
  face: Reference | null;
}

/** What the form starts with, and what a field has that the user has not touched. */
export function startImport(typed: Partial<ImportValues>, target: ImportTarget, features: readonly FeatureView[], imports: ImportsView, file: string, intent: string): ImportValues {
  return {
    unit: 'mm',
    full_size: false,
    one_to: asText(imports.one_to),
    on: target.face === null ? 'XY' : 'face',
    offset_mm: '',
    up: '+Z',
    origin: 'base',
    at_mm: ['0', '0'],
    turn_deg: '',
    id: freeId('reference', features.map((f) => f.id)),
    intent,
    ...originOf(imports.files.find((known) => known.file === file)),
    ...typed,
  };
}

/** The project's new scale, before what it applies to, or nothing when it stays. */
function scaleCall(one_to: number, imports: ImportsView): EditCall[] {
  return one_to === imports.one_to ? [] : [{ tool: 'set_scale', input: { one_to } }];
}

/**
 * The calls that put the file into its part, with `parameters` the names an
 * expression may use, or `null` while something they need is missing.
 */
export function importCalls(values: ImportValues, picked: PickedFile, target: ImportTarget, imports: ImportsView, parameters: string[]): EditCall[] | null {
  const quantity = (text: string) => (text.trim() === '' ? null : quantityValue(text.trim(), parameters));
  const [id, intent] = [values.id.trim(), values.intent.trim()];
  const [x, y] = values.at_mm.map(quantity);
  const one_to = values.full_size ? scaleIn(values.one_to) : imports.one_to;
  if (id === '' || intent === '' || x == null || y == null || one_to === null || (values.on === 'face' && target.face === null)) return null;

  const [offset, turn] = [quantity(values.offset_mm), quantity(values.turn_deg)];
  const keep = keepCall(picked, values, imports.files.find((known) => known.file === picked.file));
  return [
    ...scaleCall(one_to, imports),
    ...(target.made ? [target.made] : []),
    ...(keep ? [keep] : []),
    {
      tool: 'add_import',
      input: {
        part: target.part,
        id,
        intent,
        file: picked.file,
        on: (values.on === 'face' ? target.face : { plane: values.on, ...(offset !== null && { offset_mm: offset }) }) as InputValue,
        // What each leaves out is what the tool takes by itself.
        ...(hasNoUnit(picked.file) && values.unit !== 'mm' && { unit: values.unit }),
        ...(values.full_size && { full_size: true }),
        ...(values.up !== '+Z' && { up: values.up }),
        ...(values.origin !== 'file' && { origin: values.origin }),
        ...((x !== 0 || y !== 0) && { at_mm: [x, y] }),
        ...(turn !== null && turn !== 0 && { turn_deg: turn }),
      },
    },
  ];
}

/** Whether the file does not say what its numbers are. */
export const hasNoUnit = (file: string): boolean => /\.(stl|obj)$/.test(file);

/** Whether its outlines go into a sketch (F-701). */
export const isDrawing = (file: string): boolean => /\.(svg|dxf)$/.test(file);

// -------------------------------------------------------------- blueprints

/** The views a drawing shows the model from, as the view menu names them. */
export const SHOWN_FROM = ['front', 'back', 'right', 'left', 'top', 'bottom'] as const satisfies readonly StandardView[];
export type ShownFrom = (typeof SHOWN_FROM)[number];

/** How the image lies for each: its plane, whether it reads from behind that, and by how much it is turned so that it stands upright in that view. */
const LIES: Record<ShownFrom, { plane: BasePlane; reverse: boolean; turn: number }> = {
  front: { plane: 'XZ', reverse: false, turn: 0 },
  back: { plane: 'XZ', reverse: true, turn: 0 },
  right: { plane: 'YZ', reverse: false, turn: 0 },
  left: { plane: 'YZ', reverse: true, turn: 0 },
  top: { plane: 'XY', reverse: false, turn: 0 },
  // Seen from below, the front of the model is at the top.
  bottom: { plane: 'XY', reverse: true, turn: 180 },
};

/** From where a blueprint shows the model. */
export const shownFrom = ({ plane, reverse = false }: Pick<Blueprint, 'plane' | 'reverse'>): ShownFrom =>
  SHOWN_FROM.find((view) => LIES[view].plane === plane && LIES[view].reverse === reverse)!;

/** A point of the image, in pixels from its left and top edge, as typed or clicked. */
export type Spot = [string, string];

/** What the blueprint form holds. */
export interface BlueprintValues extends Origin {
  name: string;
  from: ShownFrom;
  /** The two points the user knows the distance between. */
  one: Spot;
  other: Spot;
  apart: string;
  unit: Unit;
  /** Whether that is the distance on the real thing, so the project's scale applies. */
  full_size: boolean;
  one_to: string;
  /** Where the first point lies in the plane. */
  at_mm: [string, string];
  offset_mm: string;
  turn_deg: string;
  opacity_pct: number;
  locked: boolean;
}

/** What the form starts with: the values of `laid`, or those of a new blueprint. */
export function startBlueprint(laid: BlueprintView | null, file: string, imports: ImportsView): BlueprintValues {
  const origin = originOf(imports.files.find((known) => known.file === file));
  const shared = { ...origin, one_to: asText(imports.one_to) };
  if (laid === null) {
    return {
      ...shared,
      name: freeId('blueprint', imports.blueprints.map((b) => b.id)),
      from: 'front',
      one: ['', ''],
      other: ['', ''],
      apart: '',
      unit: 'mm',
      full_size: true,
      at_mm: ['0', '0'],
      offset_mm: '0',
      turn_deg: '0',
      opacity_pct: 60,
      locked: true,
    };
  }
  const { blueprint } = laid;
  const from = shownFrom(blueprint);
  const spot = ([x, y]: [number, number]): Spot => [asText(x), asText(y)];
  return {
    ...shared,
    name: laid.id,
    from,
    one: spot(blueprint.from_px),
    other: spot(blueprint.to_px),
    apart: asText(blueprint.apart_mm),
    unit: 'mm',
    full_size: blueprint.full_size ?? false,
    at_mm: spot(blueprint.at_mm ?? [0, 0]),
    offset_mm: asText(blueprint.offset_mm ?? 0),
    turn_deg: asText(turned((blueprint.turn_deg ?? 0) - LIES[from].turn)),
    opacity_pct: blueprint.opacity_pct,
    locked: blueprint.locked ?? false,
  };
}

/** An angle from above -180 to 180 degrees. */
function turned(deg: number): number {
  const turn = ((deg % 360) + 360) % 360;
  return turn > 180 ? turn - 360 : turn;
}

/** The point `spot` holds, or `null` while it holds none on an image of `size_px`. */
export function pointIn(spot: Spot, size_px: [number, number]): [number, number] | null {
  const [x, y] = spot.map(numberIn);
  return x != null && y != null && x >= 0 && y >= 0 && x <= size_px[0] && y <= size_px[1] ? [x, y] : null;
}

/** The nearest two points may be, in pixels, as the core has it: a click is a pixel off now and then. */
export const LEAST_APART_PX = 10;

/** Whether the two points are there and too near to each other to say how large the image is. */
export function tooNear(one: [number, number] | null, other: [number, number] | null): boolean {
  return one !== null && other !== null && Math.hypot(other[0] - one[0], other[1] - one[1]) < LEAST_APART_PX;
}

/** The typed distance in millimetres, or `null` while there is none above zero. */
export function apartIn({ apart, unit }: Pick<BlueprintValues, 'apart' | 'unit'>): number | null {
  const value = numberIn(apart);
  return value === null || value <= 0 ? null : Number((value * UNITS[unit]).toFixed(6));
}

/** How wide an image shows before the user has said how large it is, in mm on the model. */
const AT_FIRST_MM = 200;

/** The size and the place an image has until then: around the model's origin, and standing on the ground in a view from a side. */
function atFirst(from: ShownFrom, [wide, high]: [number, number]): Pick<Blueprint, 'from_px' | 'to_px' | 'apart_mm' | 'at_mm'> {
  const { plane, reverse, turn } = LIES[from];
  const tall = (AT_FIRST_MM * high) / wide;
  return {
    from_px: [0, high / 2],
    to_px: [wide, high / 2],
    apart_mm: AT_FIRST_MM,
    // The left edge as the image is read, which lies ahead where it is read from behind.
    at_mm: [(reverse !== (turn === 180) ? 1 : -1) * (AT_FIRST_MM / 2), plane === 'XY' ? 0 : tall / 2],
  };
}

/** The two axes of the plane the image lies in, by which its first point is placed. */
export function axesOf(from: ShownFrom): [string, string] {
  const [across, up] = LIES[from].plane;
  return [across!, up!];
}

/** What the form can make now. */
export interface LaidCalls {
  calls: EditCall[];
  id: string;
  /** Whether the image is at its true size, so it can be added. Before that it shows at some size, to click the points on. */
  sized: boolean;
}

/** The calls that lay the image down, or `null` while a field holds what no blueprint can have. */
export function blueprintCalls(values: BlueprintValues, picked: Pick<PickedFile, 'file' | 'name' | 'bytes'> & { size_px: [number, number] }, imports: ImportsView): LaidCalls | null {
  const id = partId(values.name);
  const one_to = values.full_size ? scaleIn(values.one_to) : imports.one_to;
  const [atX, atY, offset, turn] = [...values.at_mm, values.offset_mm, values.turn_deg].map(numberIn);
  if (id === '' || one_to === null || atX == null || atY == null || offset == null || turn == null) return null;

  const { plane, reverse, turn: upright } = LIES[values.from];
  const [one, other, apart_mm] = [pointIn(values.one, picked.size_px), pointIn(values.other, picked.size_px), apartIn(values)];
  const sized = one !== null && other !== null && apart_mm !== null && !tooNear(one, other);
  const size: Pick<Blueprint, 'from_px' | 'to_px' | 'apart_mm' | 'full_size' | 'at_mm'> = sized
    ? { from_px: one, to_px: other, apart_mm, ...(values.full_size && { full_size: true }), ...((atX !== 0 || atY !== 0) && { at_mm: [atX, atY] }) }
    : atFirst(values.from, picked.size_px);
  const angle = turned(turn + upright);
  const blueprint: Blueprint = {
    file: picked.file,
    plane,
    ...(offset !== 0 && { offset_mm: offset }),
    ...(reverse && { reverse }),
    ...(angle !== 0 && { turn_deg: angle }),
    ...size,
    opacity_pct: values.opacity_pct,
    ...(values.locked && { locked: true }),
  };
  const keep = keepCall(picked, values, imports.files.find((known) => known.file === picked.file));
  return {
    calls: [...scaleCall(one_to, imports), ...(keep ? [keep] : []), { tool: 'set_blueprint', input: { id, blueprint } }],
    id,
    sized,
  };
}
