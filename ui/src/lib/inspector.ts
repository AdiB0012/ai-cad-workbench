// What Assemble mode's inspector says of the thing that is picked (F-111,
// F-117 to F-119): a part at its place, an element of the skeleton, an
// interface between parts, a moving joint, a parameter the layout hangs on, or
// a kind of bought part. The core works out every number (AD-04); this file
// finds what is picked and puts it into the shape the panel draws. Gear pairs
// get their own lines here once the core has them (ACW-97).
import { elementFields, elementKind, INTERFACE, placeFields, standsOn, standsText, unplaced } from './assembly';
import type { Bought, ElementView, Frame, InterfaceView, JointView, ParameterView, PartView, PlaceView, Selected, Vec3 } from './core';
import type { CoreState } from './core-state.svelte';
import { madeBy } from './fits';
import { selectedComponent, type Placed } from './swap';
import { boughtKey, boughtName } from './gist';
import { t } from './i18n/index.svelte';
import { lifecycleLabel } from './lifecycle';
import { interfaceFields, interfaceWord, jointSizes, jointWord, outlineWord, points, sideWord } from './interfaces';
import { anchorName, calledAt, FACE, jointFields, jointName, rangeWords } from './moving';
import { massLine } from './mass';
import { featureName, partName, pathName, placeName } from './names.svelte';
import { instead, sizeText } from './references';
import { madeForLine } from './target';
import type { View } from './view.svelte';

/** A name and its value. */
export type Line = [label: string, value: string];

/** What the inspector shows, in the order it draws it. */
export interface Inspected {
  /** Names the thing: its kind, and what it is called. */
  key: string;
  title: string;
  subtitle: string;
  /** The part whose eye and "Show only" stand beside the title. */
  part: string | null;
  /** What was written, and the action that opens its form. */
  inputs: { lines: Line[]; edit: string } | null;
  /** What the core worked out of it: the main value, or why there is none, and more about it. */
  result: { main: Line | null; error: string | null; lines: Line[] };
  table: { title: string; columns: string[]; rows: string[][] } | null;
  /** Why it is as it is, in the words of who made it (F-207). */
  reason: string | null;
  /** Who works out what. */
  note: string | null;
  /** The component of the library it is. */
  component: string | null;
  /** The bought component that is selected, which another one can take the place of (F-405). */
  swap: Placed | null;
}

const EMPTY: Omit<Inspected, 'key' | 'title' | 'subtitle' | 'result'> = {
  part: null,
  inputs: null,
  table: null,
  reason: null,
  note: null,
  component: null,
  swap: null,
};

/** A point of the project, in mm. */
function pointText(point: Vec3): string {
  // Not "-0.00": a turn leaves such a zero.
  const [x, y, z] = point.map((value) => (Math.abs(value) < 0.005 ? 0 : value).toFixed(2)) as [string, string, string];
  return t('preview.point', { x, y, z });
}

const AXES = ['X', 'Y', 'Z'];

/** A quantity of a form with its unit: an expression says itself what it is. */
const quantityText = (text: string, unit: string) => (/^-?[\d.,]+$/.test(text) ? `${text}${unit}` : text);

/** The lines of three quantities along the axes, or none where all of them are zero. */
function tripleLines(name: 'layout.offset' | 'layout.turn' | 'layout.at' | 'layout.through' | 'layout.from' | 'layout.to' | 'interface.middle', values: string[], unit: string, all = false): Line[] {
  return values.flatMap((text, i): Line[] =>
    all || Number(text) !== 0 ? [[t('layout.field', { field: t(name), axis: AXES[i]! }), quantityText(text, unit)]] : [],
  );
}

/** What the part itself says, at every place it stands at. */
function partLines(part: PartView): Line[] {
  const said = instead(part);
  if (said) return [[t('inspector.status'), t(said)]];
  return [
    ...(part.made_for ? ([[t('target.madeFor'), madeForLine(part.made_for, t)]] as Line[]) : []),
    ...(part.weight ? ([[t('inspector.mass'), massLine(part.weight, t)]] as Line[]) : []),
    [t('inspector.status'), lifecycleLabel(part.lifecycle, t)],
  ];
}

function placed(core: CoreState, place: PlaceView, part: PartView): Inspected {
  const fields = placeFields(place, part.id, place.place, null, '');
  const held = fields.held === 'face' ? fields.face : fields.held === 'origin' ? t('layout.heldOrigin') : t('layout.heldAxis', { axis: fields.held });
  const others = core.places.filter((p) => p.part === part.id && p.place !== place.place);
  const on = standsText(place, core.places, t);
  return {
    ...EMPTY,
    key: `place ${place.place}`,
    title: placeName(place.place, part.id),
    subtitle: t(place.place === part.id ? 'inspector.placeOn' : 'inspector.placeOf', { part: partName(part.id), element: on }),
    part: part.id,
    inputs: {
      lines: [
        [t('layout.on'), on],
        ...(place.mirrors ? ([[t('field.across'), place.mirrors.across]] as Line[]) : ([[t('layout.held'), held]] as Line[])),
        ...(fields.flip ? ([[t('layout.flip'), t('inspector.yes')]] as Line[]) : []),
        ...tripleLines('layout.offset', fields.offset, ' mm'),
        ...tripleLines('layout.turn', fields.turn, '°'),
      ],
      edit: `layout.place.${place.place}`,
    },
    result: {
      main: place.pose ? [t('inspector.position'), pointText(place.pose.move_mm)] : null,
      error: place.error?.detail ?? (place.waits ? t('inspector.waits') : null),
      lines: partLines(part),
    },
    table:
      others.length > 0
        ? {
            title: t('inspector.otherPlaces', { part: partName(part.id) }),
            columns: [t('inspector.place'), t('layout.on')],
            rows: others.map((other) => [placeName(other.place, other.part), standsText(other, core.places, t)]),
          }
        : null,
    reason: place.intent?.text ?? null,
    note: t('inspector.placeNote'),
  };
}

function loose(part: PartView): Inspected {
  return {
    ...EMPTY,
    key: `part ${part.id}`,
    title: partName(part.id),
    subtitle: t('inspector.notPlaced'),
    part: part.id,
    inputs: { lines: [[t('layout.on'), '–']], edit: `layout.part.${part.id}` },
    result: { main: null, error: null, lines: partLines(part) },
  };
}

/** Where an element is, or of a space how much room it has. */
function whereIs(frame: Frame | null): [string, string] | null {
  if (!frame) return null;
  return frame.size ? [t('inspector.roomInside'), sizeText(frame.size)] : [t('inspector.goesThrough'), pointText(frame.point)];
}

function element(core: CoreState, one: ElementView): Inspected {
  const fields = elementFields(one);
  const on = core.places.filter((place) => standsOn(place.input) === one.name);
  const lines: Line[] =
    one.kind === 'plane'
      ? [[t('layout.along'), fields.plane], [t('layout.offset'), quantityText(fields.offset, ' mm')]]
      : one.kind === 'space'
        ? [...tripleLines('layout.from', fields.from, ' mm', true), ...tripleLines('layout.to', fields.to, ' mm', true)]
        : [
            ...(one.kind === 'axis' ? ([[t('layout.along'), fields.axis]] as Line[]) : []),
            ...tripleLines(one.kind === 'axis' ? 'layout.through' : 'layout.at', fields.at, ' mm', true),
          ];
  return {
    ...EMPTY,
    key: `element ${one.name}`,
    title: one.name,
    subtitle: t('inspector.element', { kind: elementKind(one, t) }),
    inputs: { lines, edit: `layout.element.${one.name}` },
    result: { main: whereIs(one.frame), error: one.error, lines: [] },
    table:
      on.length > 0
        ? {
            title: t('inspector.standsOnIt'),
            columns: [t('inspector.place'), t('layout.part')],
            rows: on.map(({ place, part }) => [placeName(place, part), partName(part)]),
          }
        : null,
    reason: one.intent?.text ?? null,
    note: t('inspector.elementNote'),
  };
}

function shared(core: CoreState, one: InterfaceView): Inspected {
  const fields = interfaceFields(one, '');
  const rows = [
    ...one.taken.map(({ part, feature, side }) => [
      partName(part),
      featureName(part, feature),
      sideWord(one, side),
    ]),
    ...core.places
      .filter((place) => standsOn(place.input) === INTERFACE + one.name)
      .map(({ place, part }) => [placeName(place, part), '–', t('inspector.standsHere')]),
  ];
  const word = jointWord(one);
  const outline = outlineWord(one);
  return {
    ...EMPTY,
    key: `interface ${one.name}`,
    title: one.name,
    subtitle: t('inspector.interface', { element: fields.on }),
    inputs: {
      lines: [
        [t('interface.on'), fields.on],
        ...tripleLines('interface.middle', fields.at, ' mm', true),
        ...(Number(fields.turn) === 0 ? [] : ([[t('layout.turn'), quantityText(fields.turn, '°')]] as Line[])),
        ...(word ? ([[t('interface.joint'), `${interfaceWord(one)}, ${word}`]] as Line[]) : []),
        ...jointSizes(one),
        ...(outline ? ([[t('interface.outline'), outline]] as Line[]) : []),
      ],
      edit: `layout.interface.${one.name}`,
    },
    result: {
      main: null,
      error: one.error,
      lines: one.holes.map(({ id, at_mm }): Line => [t(points(fields.joint) ? 'interface.place' : 'interface.hole', { hole: id }), pointText(at_mm)]),
    },
    table: rows.length > 0 ? { title: t('interface.sides'), columns: [t('layout.part'), t('inspector.feature'), t('interface.sideOf')], rows } : null,
    reason: one.intent?.text ?? null,
    note: t('inspector.interfaceNote'),
  };
}

function moving(core: CoreState, one: JointView): Inspected {
  const fields = jointFields(one, '', '', '');
  const called = (place: string) => calledAt(place, core.places);
  const spot = (at: string, face: string, place: string) =>
    at === FACE ? face : at.startsWith('axis.') ? t('moving.axisOf', { axis: anchorName(at), place: called(place) }) : anchorName(at);
  const where = spot(fields.at, fields.face, one.moves);
  const range = rangeWords(one);
  const along = one.carries;
  return {
    ...EMPTY,
    key: `joint ${one.joint}`,
    title: one.joint,
    subtitle: t('moving.joint'),
    inputs: {
      lines: [
        [t('moving.moves'), called(one.moves)],
        [t('moving.on'), one.on === null ? t('moving.project') : called(one.on)],
        [t('moving.kindOf'), t(`moving.kind.${one.kind}`)],
        ...(one.kind === 'fixed' ? [] : ([[t(one.kind === 'slider' ? 'moving.along' : 'moving.about'), where]] as Line[])),
        ...(fields.onAt === '' ? [] : ([[t('moving.onAt'), spot(fields.onAt, fields.onFace, one.on ?? '')]] as Line[])),
      ],
      edit: `layout.joint.${one.joint}`,
    },
    result: {
      main: one.axle ? [t('inspector.goesThrough'), pointText(one.axle.point)] : null,
      error: one.error?.detail ?? (one.waits ? t('inspector.waits') : null),
      lines: [...(range === null ? [] : ([[t('moving.goes'), range]] as Line[])), ...(one.in_loop_with.length === 0 ? [] : ([[t('moving.loopWith'), one.in_loop_with.map((name) => jointName(name, core.places)).join(', ')]] as Line[]))],
    },
    table: along.length > 0 ? { title: t('moving.goesAlong', { place: called(one.moves) }), columns: [t('inspector.place'), t('layout.part')], rows: along.map((place) => [called(place), partName(core.places.find((p) => p.place === place)?.part ?? place)]) } : null,
    reason: one.intent?.text ?? null,
    note: t('moving.note'),
  };
}

function parameter({ name, expression, value, error, used_by }: ParameterView): Inspected {
  const users: string[][] = [
    ...used_by.elements.map((user) => [user, t('layout.skeleton')]),
    ...used_by.interfaces.map((user) => [user, t('layout.interfaces')]),
    ...used_by.places.map((user) => [user, t('inspector.place')]),
    ...used_by.joints.map((user) => [user, t('moving.joint')]),
    ...used_by.features.map((user) => [pathName(user), t('inspector.feature')]),
    ...used_by.parameters.map((user) => [user, t('inspector.parameterKind')]),
    ...used_by.rules.map((user) => [user, t('inspector.rule')]),
    ...used_by.slots.map((user) => [user, t('inspector.slot')]),
  ];
  return {
    ...EMPTY,
    key: `parameter ${name}`,
    title: name,
    subtitle: t('inspector.parameter'),
    inputs: { lines: [[t('layout.value'), expression]], edit: `layout.parameter.${name}` },
    result: { main: value === null ? null : [t('layout.value'), value], error, lines: [] },
    table: users.length > 0 ? { title: t('inspector.usedBy'), columns: [t('layout.name'), t('layout.kindOf')], rows: users } : null,
  };
}

function bought({ item, count, at }: Bought): Inspected {
  return {
    ...EMPTY,
    key: `bought ${boughtKey(item)}`,
    title: boughtName(item),
    subtitle: t(item.component ? 'inspector.component' : 'inspector.standardPart'),
    result: { main: [t('inspector.inProject'), t('bought.count', { count })], error: null, lines: [] },
    table: {
      title: t('inspector.whereItIs'),
      columns: [t('layout.part'), t('inspector.feature'), t('inspector.count')],
      rows: at.map(({ part, feature, count: each }) => [partName(part), featureName(part, feature), String(each)]),
    },
    component: item.component?.id ?? null,
  };
}

/** The kind of bought part a face, an edge or a feature belongs to. */
function boughtOf(core: CoreState, { part, reference }: Selected): Bought | undefined {
  if (!reference) return undefined;
  const names = 'face' in reference ? [reference.face] : 'edge' in reference ? reference.edge : [];
  return core.bought.find(({ at }) =>
    at.some((holder) => holder.part === part && ('feature' in reference ? reference.feature === holder.feature : names.some((name) => madeBy(holder.feature, name)))),
  );
}

/**
 * What the inspector shows: what the open form of the left panel is about,
 * or what is selected, whichever the user turned to last. A part stands at
 * the place that was clicked in the view, else at its first one.
 */
export function inspected(core: CoreState, view: View): Inspected | null {
  const form = view.layoutForm;
  const last = core.selectedRefs.at(-1);
  if (form && (view.formLast || !last)) {
    if (form.kind === 'element') {
      const one = core.skeleton.find((e) => e.name === form.name);
      return one ? element(core, one) : null;
    }
    if (form.kind === 'interface') {
      const one = core.interfaces.find((i) => i.name === form.name);
      return one ? shared(core, one) : null;
    }
    if (form.kind === 'joint') {
      const one = core.joints.find((j) => j.joint === form.name);
      return one ? moving(core, one) : null;
    }
    // The scale is about no one thing, and a steering says all of itself in the panel.
    if (form.kind === 'scale' || form.kind === 'steering') return null;
    if (form.kind === 'parameter') {
      const one = core.parameters.find((p) => p.name === form.name);
      return one ? parameter(one) : null;
    }
    const shown = ofPart(core, form.part, form.place);
    return shown && form.part !== null ? { ...shown, swap: selectedComponent(core, { part: form.part, kind: 'part', reference: null }) } : shown;
  }
  if (!last) return null;
  const kind = boughtOf(core, last);
  const shown = kind ? bought(kind) : ofPart(core, last.part, view.pickedPlace);
  return shown && { ...shown, swap: selectedComponent(core, last) };
}

function ofPart(core: CoreState, id: string | null, at: string | null): Inspected | null {
  const part = core.parts.find((p) => p.id === id);
  if (!part) return null;
  const places = core.places.filter((p) => p.part === id);
  const place = places.find((p) => p.place === at) ?? places[0];
  return place ? placed(core, place, part) : loose(part);
}

/** What the Checks tab says of the assembly as a whole. */
export interface AssemblyCheck {
  status: 'pass' | 'fail' | 'note' | 'none';
  detail: string;
  /** The action that goes on from here, such as placing the first part that stands nowhere. */
  action: string | null;
}

/**
 * Whether every part stands where the layout puts it. A place the core could
 * not work out is a failure; a part without a place is only not there yet.
 */
export function placesCheck(core: CoreState): AssemblyCheck {
  const broken = core.places.filter((place) => place.error !== null);
  if (broken.length > 0) {
    return {
      status: 'fail',
      detail: t('assembly.broken', { places: broken.map(({ place, part }) => placeName(place, part)).join(', ') }),
      action: `layout.place.${broken[0]!.place}`,
    };
  }
  const nowhere = unplaced(core.parts, core.places);
  if (nowhere.length > 0) {
    return {
      status: 'note',
      detail: t('assembly.unplaced', { parts: nowhere.map((part) => partName(part.id)).join(', ') }),
      action: `layout.part.${nowhere[0]!.id}`,
    };
  }
  if (core.places.some((place) => place.waits)) return { status: 'none', detail: t('assembly.waits'), action: null };
  return { status: 'pass', detail: t('assembly.placed', { count: core.places.length }), action: null };
}
