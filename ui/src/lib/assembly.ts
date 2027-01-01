// Assemble mode's words and form values (F-111, F-117, F-119): what the
// left panel and the viewport say of the skeleton and of the parts' places,
// and what a form sends to `set_skeleton` and `place_part`. The core works
// out every position; nothing here computes geometry.
import type { ComponentCategory, EditResult, ElementView, Frame, InputValue, JointView, ParameterView, PartView, PlaceView } from './core';
import type { CoreState } from './core-state.svelte';
import type { MessageKey } from './i18n/index.svelte';
import { partName, placeName } from './names.svelte';
import type { View } from './view.svelte';
import type { SkeletonMark } from './viewport/skeleton';

type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;
type Input = Record<string, InputValue>;

/** The names an expression uses, also inside lists and groups. */
export function namesIn(value: InputValue | undefined): string[] {
  if (Array.isArray(value)) return value.flatMap(namesIn);
  if (typeof value !== 'object' || value === null) return [];
  if (typeof value.expr === 'string') return wordsOf(value.expr);
  return Object.values(value).flatMap(namesIn);
}

const wordsOf = (expression: string): string[] => expression.match(/[A-Za-z_]\w*/g) ?? [];

/** What the core's slices say of the layout. */
type Layout = Pick<CoreState, 'parameters' | 'skeleton' | 'interfaces' | 'places' | 'joints'>;

/**
 * The parameters the layout hangs on, such as the wheelbase: each one an
 * element, an interface, a place or a joint names, and each one those are
 * made of. They are what the skeleton's section shows first, since a change
 * of one moves parts.
 */
export function layoutParameters({ parameters, skeleton, interfaces, places, joints }: Layout): ParameterView[] {
  const used = new Set<string>();
  const wait = [...skeleton, ...interfaces, ...places, ...joints].flatMap(({ input }) => namesIn(input));
  for (let name = wait.pop(); name !== undefined; name = wait.pop()) {
    const parameter = parameters.find((p) => p.name === name);
    if (parameter && !used.has(name)) {
      used.add(name);
      wait.push(...wordsOf(parameter.expression));
    }
  }
  return parameters.filter((p) => used.has(p.name));
}

/** Names the whole assembly where an export's answer goes by what was exported (F-703). No part has a hyphen in its id. */
export const ASSEMBLY = 'whole-assembly';

/** The parts that stand nowhere, in the model's order. */
export function unplaced(parts: PartView[], places: PlaceView[]): PartView[] {
  // The whole part stands for its pieces (F-803).
  return parts.filter((part) => part.piece === undefined && !places.some((p) => p.part === part.id));
}

/** The names of what the glTF of the whole assembly leaves out (F-703): the places that nobody can work out, and the parts without one. */
export function leftOut({ parts, places }: { parts: PartView[]; places: PlaceView[] }): string[] {
  const lost = places.filter((place) => place.error || place.waits).map(({ place, part }) => placeName(place, part));
  return [...lost, ...unplaced(parts, places).map(({ id }) => partName(id))];
}

/** What an element is, such as `axis Y`. */
export function elementKind({ kind, input }: ElementView, t: Translate): string {
  if (kind === 'point' || kind === 'space') return t(`layout.kind.${kind}`);
  const way = (input[kind] as { plane?: string; axis?: string } | undefined)?.[kind];
  return t(`layout.kind.${kind}`, { way: way ?? '' });
}

/** The parts a change moves, each with its places unless one has the part's own name: `Chassis, Wheel (wheel_fl, wheel_fr)`. */
export function movedParts(moves: EditResult['moves']): string {
  const parts = [...new Set(moves.map((m) => m.part))].sort();
  const text = parts.map((part) => {
    const places = moves.filter((m) => m.part === part).map((m) => m.place);
    return places.length === 1 && places[0] === part ? partName(part) : `${partName(part)} (${places.join(', ')})`;
  });
  return text.join(', ');
}

/** A free name for a new place of `part`: its own id, else `part_2` and so on. */
export function freePlace(part: string, places: PlaceView[]): string {
  const taken = (name: string) => places.some((p) => p.place === name);
  if (!taken(part)) return part;
  let n = 2;
  while (taken(`${part}_${n}`)) n += 1;
  return `${part}_${n}`;
}

/** What a component's part is called before the user names it: by what it is, and with a number where the project has one. */
export function freeName(category: ComponentCategory, parts: PartView[], places: PlaceView[]): string {
  const base = category.startsWith('motor') ? 'motor' : category === 'other' ? 'component' : category;
  const taken = (name: string) => parts.some((p) => p.id === name) || places.some((p) => p.place === name);
  if (!taken(base)) return base;
  let n = 2;
  while (taken(`${base}_${n}`)) n += 1;
  return `${base}_${n}`;
}

const NUMBER = /^-?\d+(?:[.,]\d+)?$/;

/** A typed length or angle as the tools take it: a number, or anything else as an expression. */
export function quantity(text: string): number | { expr: string } {
  const trimmed = text.trim();
  return NUMBER.test(trimmed) ? Number(trimmed.replace(',', '.')) : { expr: trimmed };
}

/** A quantity as a form shows it. */
export function shown(value: InputValue | undefined): string {
  if (typeof value === 'number') return String(value);
  const expr = (value as { expr?: InputValue } | null | undefined)?.expr;
  return typeof expr === 'string' ? expr : '0';
}

const three = (value: InputValue | undefined): string[] => [0, 1, 2].map((i) => shown(Array.isArray(value) ? value[i] : undefined));

/** What the element form asks: the fields of every kind, so switching the kind keeps what was typed. */
export interface ElementFields {
  name: string;
  kind: ElementView['kind'];
  plane: string;
  offset: string;
  axis: string;
  at: string[];
  /** The smallest corner of a space, and its largest (F-407). */
  from: string[];
  to: string[];
  intent: string;
}

export function elementFields(element: ElementView | null): ElementFields {
  const plane = element?.input.plane as Input | undefined;
  const axis = element?.input.axis as Input | undefined;
  const space = element?.input.space as Input | undefined;
  return {
    name: element?.name ?? '',
    kind: element?.kind ?? 'axis',
    plane: String(plane?.plane ?? 'XY'),
    offset: shown(plane?.offset_mm),
    axis: String(axis?.axis ?? 'Y'),
    at: three(axis?.through_mm ?? element?.input.point_mm),
    from: three(space?.from_mm),
    to: three(space?.to_mm),
    intent: '',
  };
}

const intentOf = (text: string): { intent?: string } => (text.trim() === '' ? {} : { intent: text.trim() });

/** The `set_skeleton` input for the form, or `null` while a field it needs is empty. */
export function elementCall({ name, kind, plane, offset, axis, at, from, to, intent }: ElementFields): Input | null {
  const values = kind === 'plane' ? [offset] : kind === 'space' ? [...from, ...to] : at;
  if (name.trim() === '' || values.some((v) => v.trim() === '')) return null;
  const what: Input =
    kind === 'plane'
      ? { plane: { plane, ...(quantity(offset) === 0 ? {} : { offset_mm: quantity(offset) }) } }
      : kind === 'axis'
        ? { axis: { axis, through_mm: at.map(quantity) } }
        : kind === 'space'
          ? { space: { from_mm: from.map(quantity), to_mm: to.map(quantity) } }
          : { point_mm: at.map(quantity) };
  return { name: name.trim(), ...what, ...intentOf(intent) };
}

/** What `standsOn` puts before the name of an interface. */
export const INTERFACE = 'interface.';

/** What a place stands on, as one text: an element by its name, an interface as `interface.<name>`. */
export function standsOn(input: Input): string {
  const on = input.on as { skeleton?: string; interface?: string } | undefined;
  return on?.interface === undefined ? (on?.skeleton ?? '') : INTERFACE + on.interface;
}

/** What a place stands on, in words: an element or an interface by its name, or the place whose mirror image it is. */
export function standsText({ input, mirrors }: PlaceView, places: readonly PlaceView[], t: Translate): string {
  return mirrors ? t('layout.mirrorOf', { place: mirroredName(mirrors.mirrored, places) }) : onName(standsOn(input));
}

/** What the place that is mirrored is called. */
export const mirroredName = (place: string, places: readonly PlaceView[]): string => placeName(place, places.find((p) => p.place === place)?.part ?? place);

/** The name in what `standsOn` says. No element has a dot in its name. */
export const onName = (on: string): string => on.replace(INTERFACE, '');

/** What the place form asks. `held` is `origin`, `X`, `Y`, `Z` or `face`, and `on` as `standsOn` says it. */
export interface PlaceFields {
  part: string;
  /** The component of the library that comes by itself, as a part named like its place (F-404). Empty for a part of the project. */
  component: string;
  /** The component that stands there by itself already, by its id. Empty for any other part. */
  stands: string;
  /** How far apart a shock's eyes are. Empty for as far as they go. */
  length: string;
  place: string;
  held: string;
  face: string;
  on: string;
  flip: boolean;
  offset: string[];
  turn: string[];
  intent: string;
}

export function placeFields(place: PlaceView | null, part: string, name: string, face: string | null, on: string): PlaceFields {
  const input = place?.input ?? {};
  const anchor = input.anchor as { face?: string; axis?: string } | undefined;
  const own = anchor?.face ?? face ?? '';
  return {
    part,
    component: '',
    stands: '',
    length: '',
    place: name,
    held: own !== '' ? 'face' : (anchor?.axis ?? 'origin'),
    face: own,
    // A mirrored place stands on nothing until the user picks something for it.
    on: place?.mirrors ? '' : standsOn(input) || on,
    flip: input.flip === true,
    offset: three(input.offset_mm),
    turn: three(input.turn_deg),
    intent: '',
  };
}

/** The `place_part` input for the form, or `null` while a field it needs is empty. */
export function placeCall({ part, component, stands, length, place, held, face, on, flip, offset, turn, intent }: PlaceFields): Input | null {
  const comes = component !== '';
  if ((part === '' && !comes) || place.trim() === '' || on === '' || (held === 'face' && face === '')) return null;
  if ([...offset, ...turn].some((v) => v.trim() === '')) return null;
  const some = (values: string[]) => values.some((v) => quantity(v) !== 0);
  return {
    ...(comes ? { part: place.trim(), component } : { part, ...(place.trim() === part ? {} : { place: place.trim() }) }),
    ...(length.trim() !== '' && (comes || stands !== '') ? { component: comes ? component : stands, length_mm: quantity(length) } : {}),
    ...(held === 'origin' ? {} : { anchor: held === 'face' ? { face } : { axis: held } }),
    on: { [on.startsWith(INTERFACE) ? 'interface' : 'skeleton']: onName(on) },
    ...(flip && held !== 'origin' ? { flip } : {}),
    ...(some(offset) ? { offset_mm: offset.map(quantity) } : {}),
    ...(some(turn) ? { turn_deg: turn.map(quantity) } : {}),
    ...intentOf(intent),
  };
}

/**
 * The skeleton as the viewport draws it: each element where it is, the one
 * a form has open in the accent colour, and where a waiting change puts an
 * element, in the accent colour too (F-205). The holes of the interface
 * whose form is open are marked by their names, with an arrow where a hook
 * or a tail points (F-118), and so is the axis of the joint `moving`, or the
 * point a ball swings about (F-111). With the guides off, only what is in
 * the accent colour is left, and what the place in the open form stands on.
 */
export function skeletonMarks(core: CoreState, view: View, moving: JointView | null = null): SkeletonMark[] {
  const changes = core.pendingChange?.skeleton ?? [];
  const form = view.layoutForm;
  const open = form?.kind === 'element' ? form.name : null;
  const shared = form?.kind === 'interface' ? core.interfaces.find(({ name }) => name === form.name) : undefined;
  // The joint's name stands where the element's would, on the same line.
  const named = moving && (moving.input.at as { skeleton?: string } | undefined)?.skeleton;
  // What a place stands on is an element, or an interface that lies on one.
  const on = form?.kind === 'place' ? form.on : undefined;
  const under = core.interfaces.find(({ name }) => INTERFACE + name === on)?.input.on as { skeleton?: string } | undefined;
  const wanted = (name: string) => view.guides || name === open || name === (under?.skeleton ?? on);
  return [
    ...core.skeleton.flatMap(({ name, frame }) => {
      const change = changes.find((c) => c.name === name);
      return frame && wanted(name) ? [{ frame, label: change?.after || name === named ? null : name, accent: open === name }] : [];
    }),
    ...changes.flatMap(({ name, after }) => (after ? [{ frame: after, label: name, accent: true }] : [])),
    ...(moving?.axle ? [{ frame: axleFrame(moving.kind, moving.axle), label: moving.joint, accent: true }] : []),
    // The holes the open form is about, so the user sees which one a row moves (F-118).
    ...(shared?.holes ?? []).map(({ id, at_mm, toward }) => ({
      frame: { kind: 'point' as const, point: at_mm, ...(toward && { direction: toward }) },
      label: id,
      accent: true,
    })),
  ];
}

/** A joint's axis, or the point of a ball, as an element of the skeleton is drawn. */
function axleFrame(kind: JointView['kind'], { point, direction }: NonNullable<JointView['axle']>): Frame {
  return kind === 'ball' ? { kind: 'point', point } : { kind: 'axis', point, direction };
}
