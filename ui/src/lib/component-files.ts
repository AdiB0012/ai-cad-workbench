// The form of a new component with its maker's files (F-403;
// docs/architecture.md, "A component from its files"). The core says what
// each field could be and where that stands; the form is worked out again
// from it whenever it changes, under what the user typed and picked. So a
// value nobody touched goes when its file goes, and what the user decided
// stays. A field with several values, or with one a model read from a
// picture, stays empty until the user decides.
import {
  draftOf,
  emptyHoles,
  FIELDS,
  fieldsOf,
  GROUPS,
  numberIn,
  numbersOf,
  type ComponentForm,
  type GoodGroups,
  type GroupId,
  type HolesRow,
} from './component-form';
import type { ComponentFact, FileField, FileOffer, ModelsView } from './core';
import type { MessageKey } from './i18n/index.svelte';

/**
 * What the user decided over the files, by field. A field is named as the
 * core names it: a row of holes by where it is from, such as `s1-0-2`, and
 * not by its place in the form. So what was decided about some holes never
 * counts for others, whichever side or file the user takes next.
 */
export interface Decided {
  /** The text the user typed or chose by hand, `presence.<group>` and an empty one for a removed row, `mount.<row>`, among them. */
  typed: Readonly<Record<string, string>>;
  /** The text of the value the user picked among those the files give. */
  picked: Readonly<Record<string, string>>;
}

export const UNDECIDED: Decided = { typed: {}, picked: {} };

const ROW = /^mount\.([^.]+)\./;
const ROW_KEYS = ['thread', 'layout', 'kind', 'pitch_circle_mm', 'count', 'first_deg', 'spacing_x_mm', 'spacing_y_mm', 'depth_mm', 'diameter_mm'] as const;

/** The text the form holds for a value of the files. */
export const textOf = (offer: Pick<FileOffer, 'value'>): string => String(offer.value);

/** Whether `text` is the value of `offer`, however its number is written. */
const says = (offer: FileOffer, text: string): boolean =>
  typeof offer.value === 'number' ? numberIn(text) === offer.value : text === offer.value;

/** The fields that hold one value each, with the presence of each group. */
const SINGLE: readonly string[] = [
  'maker',
  'model',
  'category',
  ...GROUPS.map((group) => `presence.${group}`),
  ...Object.entries(FIELDS).flatMap(([group, fields]) => fields.map(({ key }) => `${group}.${key}`)),
];

function read(form: ComponentForm, name: string): string {
  if (name === 'maker' || name === 'model' || name === 'category') return form[name];
  if (name.startsWith('presence.')) return form.presence[name.slice('presence.'.length) as GroupId];
  return form.text[name] ?? '';
}

function write(form: ComponentForm, name: string, text: string): void {
  if (name === 'maker' || name === 'model') form[name] = text;
  else if (name === 'category') form.category = text as ComponentForm['category'];
  else if (name.startsWith('presence.')) form.presence[name.slice('presence.'.length) as GroupId] = text as 'known';
  else form.text[name] = text;
}

/** What the files put into `field`: the only value, the one the user picked, or nothing yet. */
function settled(field: FileField, decided: Decided): string | null {
  const picked = decided.picked[field.name];
  if (picked !== undefined && field.offers.some((offer) => says(offer, picked))) return picked;
  return field.state === 'ready' && field.offers[0] ? textOf(field.offers[0]) : null;
}

/**
 * The rows of holes in the form that are not the user's own, by the core's
 * names: those the files have, and those they no longer have with something
 * the user typed in them. Holes of another side or of another STEP file than
 * the one in the form (`step`) are not of this component, so they do not
 * show; they are back once the user goes back.
 */
function rowsOf(decided: Decided, fields: readonly FileField[], step: boolean): string[] {
  const of = (names: readonly string[]) => names.flatMap((name) => ROW.exec(name)?.[1] ?? []);
  const now = new Set(of(fields.map(({ name }) => name)));
  const typed = of(Object.keys(decided.typed).filter((name) => decided.typed[name]!.trim() !== ''));
  const kept = typed.filter((row) => !(step && row.startsWith('s')));
  return [...new Set([...now, ...kept])].filter((row) => decided.typed[`mount.${row}`] === undefined);
}

/**
 * `form` with what the files say now. `start` is the form as it opened: what
 * neither the files nor the user filled in is as it is there. `step`: a STEP
 * file is among the files.
 */
export function filled(form: ComponentForm, start: ComponentForm, decided: Decided, fields: readonly FileField[], step: boolean): ComponentForm {
  const next = structuredClone(form);
  const of = new Map(fields.map((field) => [field.name, field]));
  const { typed } = decided;
  const rows = rowsOf(decided, fields, step);
  const holds = (name: string) => of.has(name) || (typed[name] ?? '').trim() !== '';
  for (const name of SINGLE) {
    const field = of.get(name);
    const group = name.startsWith('presence.') ? (name.slice('presence.'.length) as GroupId) : null;
    if (typed[name] !== undefined) write(next, name, typed[name]);
    else if (field) write(next, name, settled(field, decided) ?? '');
    else if (group && (group === 'mount' ? rows.length > 0 : FIELDS[group as keyof typeof FIELDS]?.some(({ key }) => holds(`${group}.${key}`)))) write(next, name, 'known');
    else write(next, name, read(start, name));
    // An empty field of the empty form has no text at all.
    if (next.text[name] === '' && start.text[name] === undefined) delete next.text[name];
  }
  const own = form.holes.filter((row) => row.file === undefined);
  // An empty row the user opened goes where the files bring one.
  const blank = JSON.stringify(emptyHoles());
  next.holes = [
    ...rows.map((file): HolesRow => {
      const row: HolesRow = { ...emptyHoles(), thread: '', count: '', file };
      for (const key of ROW_KEYS) {
        const name = `mount.${file}.${key}`;
        const field = of.get(name);
        if (typed[name] !== undefined) Object.assign(row, { [key]: typed[name] });
        else if (field) Object.assign(row, { [key]: settled(field, decided) ?? '' });
      }
      return row;
    }),
    ...(rows.length > 0 ? own.filter((row) => JSON.stringify(row) !== blank) : own),
  ];
  return next;
}

/** What the user decided once they changed the form from `before` to `after` by hand. */
export function decidedBy(decided: Decided, before: ComponentForm, after: ComponentForm): Decided {
  const typed: Record<string, string> = { ...decided.typed };
  for (const name of SINGLE) if (read(before, name) !== read(after, name)) typed[name] = read(after, name);
  for (const row of before.holes) {
    if (row.file === undefined) continue;
    const now = after.holes.find((other) => other.file === row.file);
    if (!now) typed[`mount.${row.file}`] = '';
    else for (const key of ROW_KEYS) if (row[key] !== now[key]) typed[`mount.${row.file}.${key}`] = now[key];
  }
  return { typed, picked: Object.fromEntries(Object.entries(decided.picked).filter(([name]) => typed[name] === undefined)) };
}

/** What the user decided once they picked `offer` for the field `name`, or none of its values. */
export function pickedFor(decided: Decided, name: string, offer: FileOffer | null): Decided {
  const without = (all: Readonly<Record<string, string>>) => Object.fromEntries(Object.entries(all).filter(([other]) => other !== name));
  return offer
    ? { typed: without(decided.typed), picked: { ...decided.picked, [name]: textOf(offer) } }
    : { typed: { ...decided.typed, [name]: '' }, picked: without(decided.picked) };
}

/** The core's name of a field the form calls `name`, or `null` for a field the files say nothing of. */
export function fileName(form: ComponentForm, name: string): string | null {
  const row = ROW.exec(name);
  if (!row) return name;
  const file = form.holes[Number(row[1])]?.file;
  return file === undefined ? null : name.replace(ROW, `mount.${file}.`);
}

/** The fields the form shows now, by the core's names. */
function shownNames(form: ComponentForm): Set<string> {
  const names = ['maker', 'model', 'category'];
  for (const group of GROUPS) {
    if (form.presence[group] !== 'known' || group === 'keep_out') continue;
    if (group === 'mount') {
      form.holes.forEach((row, i) => {
        const keys = ['thread', 'layout', 'kind', ...numbersOf(row).map(({ key }) => key)];
        names.push(...keys.flatMap((key) => fileName(form, `mount.${i}.${key}`) ?? []));
      });
    } else {
      names.push(...fieldsOf(form, group).map(({ key }) => `${group}.${key}`));
    }
  }
  return new Set(names);
}

/** The fields that wait for the user to decide, in the files' order. */
export function waitingFor(form: ComponentForm, decided: Decided, fields: readonly FileField[]): FileField[] {
  const shown = shownNames(form);
  return fields.filter((field) => shown.has(field.name) && decided.typed[field.name] === undefined && settled(field, decided) === null);
}

/** Whether a field may be left empty, so the user can say no to what the files give for it. */
export function mayBeEmpty(form: ComponentForm, name: string): boolean {
  if (name === 'maker') return true;
  const row = ROW.exec(name);
  if (row) {
    const of = form.holes.find((holes) => holes.file === row[1]);
    return of !== undefined && numbersOf(of).some(({ key, optional }) => optional && name.endsWith(`.${key}`));
  }
  const [group, key] = name.split('.');
  return FIELDS[group as keyof typeof FIELDS]?.some((field) => field.key === key && field.optional) ?? false;
}

/** What the files say of the value the form holds in `name`: where it stands, or `null` for a value of the user's own. */
export function originOf(form: ComponentForm, name: string, fields: readonly FileField[]): FileOffer | null {
  const at = fileName(form, name);
  const field = fields.find((one) => one.name === at);
  if (!field) return null;
  const row = ROW.exec(name);
  const text = row ? String(form.holes[Number(row[1])]?.[name.replace(ROW, '') as 'thread'] ?? '') : read(form, name);
  return field.offers.find((offer) => says(offer, text)) ?? null;
}

/** The key of the STEP file among a component's sources, and what the key of a datasheet's page starts with, as the core has them. */
const MODEL_FILE = 'model-file';
const SHEET_PAGE = /^datasheet-p(\d+)$/;

/** What a source of the maker's files is called in the window; `null` for any other source. */
export function sourceTitle(key: string): { key: MessageKey; params?: Record<string, string> } | null {
  if (key === MODEL_FILE) return { key: 'components.files.sourceModel' };
  const page = SHEET_PAGE.exec(key)?.[1];
  return page === undefined ? null : { key: 'components.files.sourcePage', params: { page } };
}

/**
 * The groups whose values are all what the files say, each with the keys of
 * its sources: the rule by which the core cites them once the user saves
 * (`acw_rules::component::reading::cite`).
 */
export function citedGroups(groups: GoodGroups, fields: readonly FileField[]): Partial<Record<GroupId, string[]>> {
  const cited = (name: string, values: object): string[] | null => {
    const keys = new Set<string>();
    for (const [key, value] of Object.entries(values)) {
      if (key === 'measured' || key === 'cite') continue;
      const offer = fields.find((field) => field.name === `${name}.${key}`)?.offers.find((o) => o.value === value);
      if (!offer) return null;
      if (offer.measured) keys.add(MODEL_FILE);
      for (const { page } of offer.places) keys.add(`datasheet-p${page}`);
    }
    return keys.size > 0 ? [...keys].sort() : null;
  };
  const rows = [...new Set(fields.flatMap(({ name }) => ROW.exec(name)?.[1] ?? []))];
  const out: Partial<Record<GroupId, string[]>> = {};
  for (const group of GROUPS) {
    const values = groups[group];
    if (!values || group === 'keep_out') continue;
    if (group === 'mount') {
      const each = groups.mount!.holes.map((row) => rows.reduce<string[] | null>((found, n) => found ?? cited(`mount.${n}`, row), null));
      if (each.length > 0 && each.every((keys) => keys !== null)) out.mount = [...new Set(each.flat() as string[])].sort();
    } else {
      const keys = cited(group, values);
      if (keys) out[group] = keys;
    }
  }
  return out;
}

/** The groups of the form whose values are all from the files. */
export const groupsFromFiles = (form: ComponentForm, fields: readonly FileField[]) => citedGroups(draftOf(form).groups, fields);

/** The words of the group and of the field for each value a datasheet can hold. */
export const FACT_WORDS: Record<ComponentFact, readonly MessageKey[]> = {
  maker: ['components.maker'],
  model: ['components.model'],
  category: ['components.category'],
  body_diameter: ['components.group.envelope', 'components.diameter'],
  body_length: ['components.group.envelope', 'components.length'],
  body_width: ['components.group.envelope', 'components.width'],
  body_height: ['components.group.envelope', 'components.height'],
  body_below_mount: ['components.group.envelope', 'components.sinks'],
  ears_length: ['components.group.flange', 'components.length'],
  ears_width: ['components.group.flange', 'components.width'],
  ears_thickness: ['components.group.flange', 'components.thickness'],
  boss_diameter: ['components.group.boss', 'components.diameter'],
  boss_height: ['components.group.boss', 'components.height'],
  shaft_diameter: ['components.group.shaft', 'components.diameter'],
  shaft_length: ['components.group.shaft', 'components.length'],
  shaft_offset: ['components.group.shaft', 'components.shaft.offset'],
  shaft_flat: ['components.group.shaft', 'components.shaft.flat'],
  shaft_flat_length: ['components.group.shaft', 'components.shaft.flatLength'],
  bore_diameter: ['components.group.bore', 'components.diameter'],
  holes_thread: ['components.group.mount', 'components.holes.thread'],
  holes_count: ['components.group.mount', 'components.holes.count'],
  holes_circle: ['components.group.mount', 'components.holes.circle'],
  holes_spacing_x: ['components.group.mount', 'components.holes.spacingX'],
  holes_spacing_y: ['components.group.mount', 'components.holes.spacingY'],
  holes_depth: ['components.group.mount', 'components.holes.depth'],
  holes_diameter: ['components.group.mount', 'components.diameter'],
  weight: ['components.mass.g'],
  kv: ['components.electrical.kv'],
  voltage_min: ['components.electrical.min'],
  voltage_max: ['components.electrical.max'],
  voltage_nominal: ['components.electrical.nominal'],
  current: ['components.electrical.current'],
  capacity: ['components.electrical.capacity'],
};

/** What a value a datasheet can hold is measured in. */
export function factUnit(fact: ComponentFact): MessageKey | null {
  const units: Partial<Record<ComponentFact, MessageKey>> = {
    weight: 'components.unit.g',
    kv: 'components.unit.kv',
    voltage_min: 'components.unit.v',
    voltage_max: 'components.unit.v',
    voltage_nominal: 'components.unit.v',
    current: 'components.unit.a',
    capacity: 'components.unit.mah',
  };
  if (['maker', 'model', 'category', 'holes_thread', 'holes_count'].includes(fact)) return null;
  return units[fact] ?? 'components.unit.mm';
}

/** Who gets the datasheet's pages when the assistant reads it: nobody with a model on this computer, or whom the window names. */
export function readsAt(models: ModelsView): 'here' | string {
  if (models.provider !== 'openai_compatible') return 'Anthropic';
  const { local, base_url } = models.openai_compatible;
  if (local) return 'here';
  try {
    return new URL(base_url).host;
  } catch {
    return base_url;
  }
}

/** Whether `url` can be kept as where the files are from: empty, or an address the core takes. */
export const goodUrl = (url: string): boolean => url.trim() === '' || /^https:\/\/[^\s/]+\S*$/.test(url.trim());
