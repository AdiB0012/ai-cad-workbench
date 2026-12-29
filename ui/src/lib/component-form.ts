// The form of a component's spec (F-402): what the fields hold while the
// user types, and how that turns into the draft the core saves. Every field
// holds text, since a half-typed number is none yet; a comma counts as the
// decimal point. The core checks what the values mean.
import type { ComponentCategory, ComponentDraft, ComponentFeature, ComponentSpec } from './core';
import type { MessageKey } from './i18n/index.svelte';

export const CATEGORIES: readonly ComponentCategory[] = [
  'motor_brushless',
  'motor_brushed',
  'esc',
  'servo',
  'receiver',
  'battery',
  'wheel',
  'gear',
  'spring',
  'shock',
  'ball_joint',
  'differential',
  'drive_shaft',
  'other',
];

/** The groups of values, in the order the form shows them. */
export const GROUPS = [
  'envelope',
  'span',
  'eyes',
  'rod',
  'flange',
  'boss',
  'shaft',
  'bearings',
  'bore',
  'rim',
  'hex',
  'mount',
  'keep_out',
  'mass',
  'electrical',
] as const;
export type GroupId = (typeof GROUPS)[number];

/** The groups that only some kinds of component have. */
const ONLY_FOR: Partial<Record<GroupId, readonly ComponentCategory[]>> = {
  span: ['shock', 'ball_joint', 'drive_shaft', 'other'],
  eyes: ['shock', 'ball_joint', 'other'],
  rod: ['shock', 'ball_joint', 'drive_shaft', 'other'],
  bearings: ['differential'],
  rim: ['wheel'],
  hex: ['wheel'],
};
/** What a component held by its eyes has none of: the core refuses both together. */
const NOT_WITH_EYES: readonly GroupId[] = ['flange', 'boss', 'shaft', 'bore', 'rim', 'hex', 'mount'];
const WITH_EYES: readonly string[] = ['shock', 'ball_joint'];

/** Whether the component lies on its mounting face, held by its eyes. Without a known length, unknown eyes say nothing. */
export const liesDown = ({ presence }: ComponentForm): boolean =>
  presence.eyes === 'known' || (presence.eyes === 'unknown' && presence.span === 'known');

/** The groups the form shows: those that fit its category, and any that has a value all the same. */
export function groupsOf(form: ComponentForm): GroupId[] {
  const fits = (group: GroupId) =>
    (ONLY_FOR[group]?.some((c) => c === form.category) ?? true) && !(WITH_EYES.includes(form.category) && NOT_WITH_EYES.includes(group));
  return GROUPS.filter((group) => form.presence[group] !== 'none' || fits(group));
}

/** The groups whose size may be unknown though the component has one. */
export const FEATURES: readonly ComponentFeature[] = ['flange', 'boss', 'shaft', 'bore', 'rim', 'hex', 'bearings', 'span', 'eyes', 'rod', 'mount'];

/** Whether the component has the group: it has none, it has one of unknown size, or the form holds its values. */
export type Presence = 'none' | 'unknown' | 'known';

/** One field of a group of single values. */
export interface FormField {
  key: string;
  label: MessageKey;
  unit: MessageKey | null;
  /** The choices of a select; a number without them. One without a label shows its value, and an empty one is none of the others. */
  options?: readonly { value: string; label?: MessageKey }[];
  /** It holds a word and no number. */
  word?: boolean;
  /** The field may stay empty. */
  optional?: boolean;
  /** The body's shape the field belongs to. */
  shape?: 'cylinder' | 'box';
  /** The only category with the field; another shows it while it has a value. */
  only?: ComponentCategory;
  /** One held by its eyes has no such size, and shows the field only while it has a value. */
  notWithEyes?: boolean;
}

/** The screws a mounting hole can take: the threads of the standard parts (F-401). */
export const THREADS = ['M2', 'M2.5', 'M3', 'M4', 'M5', 'M6', 'M8'] as const;

const mm = (key: string, label: MessageKey, more: Partial<FormField> = {}): FormField => ({
  key,
  label,
  unit: 'components.unit.mm',
  ...more,
});

/** The fields of each group that holds single values. The mounting holes and the keep-out zones are rows. */
export const FIELDS: Record<Exclude<GroupId, 'mount' | 'keep_out'>, readonly FormField[]> = {
  envelope: [
    {
      key: 'shape',
      label: 'components.shape',
      unit: null,
      options: [
        { value: 'cylinder', label: 'components.shape.cylinder' },
        { value: 'box', label: 'components.shape.box' },
      ],
    },
    mm('diameter_mm', 'components.diameter', { shape: 'cylinder' }),
    mm('length_mm', 'components.length'),
    mm('width_mm', 'components.width', { shape: 'box' }),
    mm('height_mm', 'components.height', { shape: 'box' }),
    mm('sinks_mm', 'components.sinks', { optional: true, notWithEyes: true }),
  ],
  flange: [
    mm('length_mm', 'components.flange.length'),
    mm('width_mm', 'components.width'),
    mm('thickness_mm', 'components.thickness'),
  ],
  boss: [mm('diameter_mm', 'components.diameter'), mm('height_mm', 'components.height')],
  shaft: [
    mm('diameter_mm', 'components.diameter'),
    mm('length_mm', 'components.length'),
    {
      key: 'side',
      label: 'components.shaft.side',
      unit: null,
      options: [
        { value: 'mount', label: 'components.shaft.mount' },
        { value: 'away', label: 'components.shaft.away' },
        { value: 'both', label: 'components.shaft.both' },
      ],
    },
    mm('offset_mm', 'components.shaft.offset', { optional: true }),
    mm('flat_mm', 'components.shaft.flat', { optional: true }),
    mm('flat_length_mm', 'components.shaft.flatLength', { optional: true }),
  ],
  bore: [mm('diameter_mm', 'components.diameter')],
  rim: [mm('diameter_mm', 'components.rim.diameter')],
  hex: [mm('across_mm', 'components.hex.across'), mm('depth_mm', 'components.hex.depth', { optional: true })],
  bearings: [{ key: 'size', label: 'components.bearings.size', unit: null, word: true }],
  span: [mm('longest_mm', 'components.span.longest'), mm('shortest_mm', 'components.span.shortest', { optional: true })],
  eyes: [
    { key: 'thread', label: 'components.holes.thread', unit: null, options: THREADS.map((value) => ({ value })) },
    mm('hole_mm', 'components.eyes.hole'),
    mm('width_mm', 'components.eyes.width'),
    { key: 'tilt_deg', label: 'components.eyes.tilt', unit: 'components.unit.degrees', optional: true },
  ],
  rod: [
    mm('diameter_mm', 'components.diameter'),
    mm('housing_mm', 'components.rod.housing', { optional: true, only: 'shock' }),
    {
      key: 'thread',
      label: 'components.rod.thread',
      unit: null,
      options: [{ value: '', label: 'components.rod.noThread' }, ...THREADS.map((value) => ({ value }))],
      optional: true,
      only: 'ball_joint',
    },
    mm('depth_mm', 'components.holes.depth', { optional: true, only: 'ball_joint' }),
  ],
  mass: [{ key: 'g', label: 'components.mass.g', unit: 'components.unit.g' }],
  electrical: [
    { key: 'kv', label: 'components.electrical.kv', unit: 'components.unit.kv', optional: true },
    { key: 'min_voltage_v', label: 'components.electrical.min', unit: 'components.unit.v', optional: true },
    { key: 'max_voltage_v', label: 'components.electrical.max', unit: 'components.unit.v', optional: true },
    { key: 'nominal_voltage_v', label: 'components.electrical.nominal', unit: 'components.unit.v', optional: true },
    { key: 'current_a', label: 'components.electrical.current', unit: 'components.unit.a', optional: true },
    { key: 'capacity_mah', label: 'components.electrical.capacity', unit: 'components.unit.mah', optional: true },
    { key: 'turn_deg', label: 'components.electrical.turn', unit: 'components.unit.degrees', optional: true },
  ],
};

/** One group of mounting holes. Only the fields of its layout and kind count. */
export interface HolesRow {
  /** Which holes of the maker's files the row is about, as the core names them; none for a row of the user's own (F-403). */
  file?: string;
  /** Empty until the user says which screw a hole of the maker's file is for. */
  thread: string;
  layout: 'circle' | 'grid';
  kind: 'threaded' | 'plain';
  pitch_circle_mm: string;
  count: string;
  first_deg: string;
  spacing_x_mm: string;
  spacing_y_mm: string;
  depth_mm: string;
  diameter_mm: string;
}
export type HolesNumber = Exclude<keyof HolesRow, 'file' | 'thread' | 'layout' | 'kind'>;

export const ZONE_KINDS = ['cooling', 'cables', 'connector', 'moving'] as const;
export const ZONE_SIDES = ['mount', 'away', 'around', 'east', 'west', 'north', 'south'] as const;

export interface ZoneRow {
  zone: (typeof ZONE_KINDS)[number];
  side: (typeof ZONE_SIDES)[number];
  reach_mm: string;
  /** Where one beside the body begins and ends, from the mounting face. Both empty for the body's whole height. */
  from_mm: string;
  to_mm: string;
}

/** Whether a zone on `side` lies beside the body and not at an end of it: only there it can be lower than the body. */
export const isBeside = (side: ZoneRow['side']): boolean => side !== 'mount' && side !== 'away';

/** What the form holds. */
export interface ComponentForm {
  maker: string;
  model: string;
  /** Empty until the user picks one of those the maker's datasheet gives. */
  category: ComponentCategory | '';
  note: string;
  license: string;
  presence: Record<GroupId, Presence>;
  measured: Record<GroupId, boolean>;
  /** The text of each single value, by `group.field`. */
  text: Record<string, string>;
  holes: HolesRow[];
  zones: ZoneRow[];
  /** Empty for no price. */
  amount: string;
  currency: string;
}

export function emptyHoles(): HolesRow {
  return {
    thread: 'M3',
    layout: 'circle',
    kind: 'threaded',
    pitch_circle_mm: '',
    count: '2',
    first_deg: '',
    spacing_x_mm: '',
    spacing_y_mm: '',
    depth_mm: '',
    diameter_mm: '',
  };
}

export function emptyZone(): ZoneRow {
  return { zone: 'cables', side: 'away', reach_mm: '', from_mm: '', to_mm: '' };
}

const record = <T>(value: (group: GroupId) => T) =>
  Object.fromEntries(GROUPS.map((group) => [group, value(group)])) as Record<GroupId, T>;

const shown = (value: number | undefined) => (value === undefined ? '' : String(value));

/** The form of `spec`, or an empty one for a new component. */
export function formOf(spec: ComponentSpec | null): ComponentForm {
  const text: Record<string, string> = { 'envelope.shape': 'cylinder', 'shaft.side': 'mount', 'eyes.thread': 'M3', 'rod.thread': '' };
  for (const [group, fields] of Object.entries(FIELDS)) {
    const values = spec?.[group as keyof typeof FIELDS] as Record<string, unknown> | null | undefined;
    for (const { key } of fields) {
      const value = values?.[key];
      if (value !== undefined && value !== null) text[`${group}.${key}`] = String(value);
    }
  }
  return {
    maker: spec?.maker ?? '',
    model: spec?.model ?? '',
    category: spec?.category ?? 'motor_brushless',
    note: spec?.note ?? '',
    license: spec?.license ?? '',
    presence: record((group) => {
      if (group === 'envelope' || spec?.[group]) return 'known';
      return spec?.unknown?.includes(group as ComponentFeature) ? 'unknown' : 'none';
    }),
    measured: record((group) => spec?.[group]?.measured ?? false),
    text,
    holes: (spec?.mount?.holes ?? []).map((h) => ({
      thread: h.thread,
      layout: h.pitch_circle_mm === undefined ? 'grid' : 'circle',
      kind: h.depth_mm === undefined ? 'plain' : 'threaded',
      pitch_circle_mm: shown(h.pitch_circle_mm),
      count: shown(h.count),
      first_deg: shown(h.first_deg),
      spacing_x_mm: shown(h.spacing_x_mm),
      spacing_y_mm: shown(h.spacing_y_mm),
      depth_mm: shown(h.depth_mm),
      diameter_mm: shown(h.diameter_mm),
    })),
    zones: (spec?.keep_out?.zones ?? []).map((z) => ({
      zone: z.zone,
      side: z.side,
      reach_mm: shown(z.reach_mm),
      from_mm: shown(z.from_mm),
      to_mm: shown(z.to_mm),
    })),
    amount: spec?.price ? String(spec.price.amount) : '',
    currency: spec?.price?.currency ?? 'EUR',
  };
}

/** The form of a new component like `spec`: another product, so nothing of it is measured. */
export function copyOf(spec: ComponentSpec, model: string): ComponentForm {
  return { ...formOf(spec), model, measured: record(() => false) };
}

/** The number `text` holds, or `null` while it holds none. */
export function numberIn(text: string | undefined): number | null {
  const raw = (text ?? '').trim().replace(',', '.');
  const value = Number(raw);
  return raw === '' || !Number.isFinite(value) ? null : value;
}

/** The fields of a group as the form shows them now. */
export function fieldsOf(form: ComponentForm, group: keyof typeof FIELDS): readonly FormField[] {
  return FIELDS[group].filter(
    (f) =>
      (f.shape === undefined || f.shape === form.text['envelope.shape']) &&
      (((f.only === undefined || f.only === form.category) && !(f.notWithEyes && WITH_EYES.includes(form.category))) ||
        (form.text[`${group}.${f.key}`] ?? '') !== ''),
  );
}

/** The numbers a row of mounting holes holds, by its layout and kind, with whether each may stay empty. */
export function numbersOf(row: HolesRow): { key: HolesNumber; optional: boolean }[] {
  return [
    ...(row.layout === 'circle'
      ? ([
          { key: 'pitch_circle_mm', optional: false },
          { key: 'count', optional: false },
          { key: 'first_deg', optional: true },
        ] as const)
      : ([
          { key: 'spacing_x_mm', optional: true },
          { key: 'spacing_y_mm', optional: true },
        ] as const)),
    row.kind === 'threaded'
      ? ({ key: 'depth_mm', optional: false } as const)
      : ({ key: 'diameter_mm', optional: false } as const),
  ];
}

/** The groups of a draft whose fields all hold what they must; the others are missing. */
export type GoodGroups = Partial<Pick<ComponentDraft, GroupId>>;

/**
 * The draft the form holds, or the fields that keep it from being one. A
 * field is named as its text is, `mount.0.count` in a row. `groups` holds
 * each group that has no such field, so a number that is being typed takes
 * nothing away from the other groups.
 */
export function draftOf(form: ComponentForm): { draft: ComponentDraft | null; groups: GoodGroups; bad: string[] } {
  const bad: string[] = [];
  /** The number of one field; nothing for an empty one that may be empty. */
  const read = (name: string, text: string | undefined, optional: boolean): number | undefined => {
    if (optional && (text ?? '').trim() === '') return undefined;
    const value = numberIn(text);
    if (value === null) bad.push(name);
    return value ?? undefined;
  };
  /** The word of one field, by the same rule. */
  const wordIn = (name: string, optional: boolean): string | undefined => {
    const word = (form.text[name] ?? '').trim();
    if (word === '' && !optional) bad.push(name);
    return word === '' ? undefined : word;
  };
  const values = (group: keyof typeof FIELDS): Record<string, unknown> => {
    const out: Record<string, unknown> = {};
    for (const field of fieldsOf(form, group)) {
      const name = `${group}.${field.key}`;
      const value = field.options || field.word ? wordIn(name, field.optional ?? false) : read(name, form.text[name], field.optional ?? false);
      if (value !== undefined) out[field.key] = value;
    }
    return { ...out, measured: form.measured[group] };
  };
  const known = (group: GroupId) => form.presence[group] === 'known';
  const single = (group: keyof typeof FIELDS) => (known(group) ? values(group) : null);

  if (form.model.trim() === '') bad.push('model');
  if (form.category === '') bad.push('category');
  const groups = {
    envelope: values('envelope'),
    flange: single('flange'),
    boss: single('boss'),
    shaft: single('shaft'),
    bore: single('bore'),
    rim: single('rim'),
    hex: single('hex'),
    bearings: single('bearings'),
    span: single('span'),
    eyes: single('eyes'),
    rod: single('rod'),
    mount: known('mount')
      ? {
          holes: form.holes.map((row, i) => {
            const hole: Record<string, unknown> = { thread: row.thread };
            if (row.thread === '') bad.push(`mount.${i}.thread`);
            for (const { key, optional } of numbersOf(row)) {
              const name = `mount.${i}.${key}`;
              const value = read(name, row[key], optional);
              // The core counts holes with whole numbers.
              if (key === 'count' && value !== undefined && !(Number.isInteger(value) && value > 0)) bad.push(name);
              if (value !== undefined) hole[key] = value;
            }
            return hole;
          }),
          measured: form.measured.mount,
        }
      : null,
    keep_out: known('keep_out')
      ? {
          zones: form.zones.map(({ zone, side, ...row }, i) => {
            const out: Record<string, unknown> = { zone, side, reach_mm: read(`keep_out.${i}.reach_mm`, row.reach_mm, false) };
            for (const key of isBeside(side) ? (['from_mm', 'to_mm'] as const) : []) {
              const value = read(`keep_out.${i}.${key}`, row[key], true);
              if (value !== undefined) out[key] = value;
            }
            return out;
          }),
          measured: form.measured.keep_out,
        }
      : null,
    mass: single('mass'),
    electrical: single('electrical'),
  };
  const amount = read('price.amount', form.amount, true);
  const draft = {
    maker: form.maker,
    model: form.model,
    category: form.category,
    note: form.note.trim() === '' ? null : form.note,
    license: form.license.trim() === '' ? null : form.license,
    unknown: FEATURES.filter((f) => form.presence[f] === 'unknown'),
    ...groups,
    price: amount === undefined ? null : { amount, currency: form.currency.trim().toUpperCase() },
  };
  const good = Object.entries(groups).filter(([group]) => !bad.some((name) => name.startsWith(`${group}.`)));
  // Every field holds what its group's type asks for once none is bad.
  return {
    draft: bad.length === 0 ? (draft as unknown as ComponentDraft) : null,
    groups: Object.fromEntries(good) as unknown as GoodGroups,
    bad,
  };
}
