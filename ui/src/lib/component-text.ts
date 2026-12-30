// How the window puts a component into words (F-400, F-402): its name, its
// sizes in one line each, what they rest on, and which of them nobody has
// confirmed.
import { FACT_WORDS, factUnit, sourceTitle } from './component-files';
import { CATEGORIES, FIELDS, GROUPS, type GroupId } from './component-form';
import type {
  ComponentCategory,
  ComponentDraft,
  ComponentFeature,
  ComponentFilesView,
  ComponentHoles,
  ComponentSpec,
  DatasheetPlace,
  FileOffer,
  MeasuredSide,
  Source,
  Unmeasured,
} from './core';
import { locale, t, type MessageKey } from './i18n/index.svelte';

/** A component's name: its maker and model. */
export function componentTitle(spec: Pick<ComponentDraft, 'maker' | 'model'>): string {
  return `${spec.maker ?? ''} ${spec.model}`.trim();
}

/** The names of sizes in one phrase, such as "body, shaft, and mounting holes". */
const sizeNames = (of: readonly Unmeasured[]) =>
  new Intl.ListFormat(locale(), { type: 'conjunction' }).format(of.map((u) => t(`components.size.${u.size}`)));

/** Which sizes nobody has measured, and which are not known at all. Empty for a component whose sizes are all measured. */
export function unmeasuredText(open: readonly Unmeasured[]): string {
  const measurable = open.filter((u) => u.basis !== 'unknown');
  const unknown = open.filter((u) => u.basis === 'unknown');
  return [
    ...(measurable.length > 0 ? [t('components.unmeasured', { sizes: sizeNames(measurable) })] : []),
    ...(unknown.length > 0 ? [t('components.unknown', { sizes: sizeNames(unknown) })] : []),
  ].join(' ');
}

/** What is left to measure on the real component, for the library's page, which marks the unknown sizes itself. */
export function toMeasureText(open: readonly Unmeasured[]): string {
  return t('components.toMeasure', { sizes: sizeNames(open) });
}

/** A number in the user's language, with the digits a size has. */
export function sizeNumber(value: number): string {
  return new Intl.NumberFormat(locale(), { maximumFractionDigits: 3, useGrouping: false }).format(value);
}

/** How many holes a group has. */
const countOf = (group: ComponentHoles) =>
  group.count ?? (group.spacing_x_mm === undefined ? 1 : 2) * (group.spacing_y_mm === undefined ? 1 : 2);

/** What screw a group of holes takes, such as "M3, up to 5.5 mm deep". */
const screwOf = ({ thread, depth_mm }: ComponentHoles) =>
  depth_mm === undefined ? t('component.holesPlain', { thread }) : t('component.holesThreaded', { thread, depth: sizeNumber(depth_mm) });

/** The mounting holes in words, those of one kind together, such as "6 × M3, threaded 6.8 mm deep". */
export function holesText(holes: readonly ComponentHoles[]): string {
  const kinds = new Map<string, number>();
  for (const group of holes) kinds.set(screwOf(group), (kinds.get(screwOf(group)) ?? 0) + countOf(group));
  return [...kinds].map(([what, count]) => t('component.holes', { count, what })).join('; ');
}

/** Lengths one after the other, such as "36.5 × 32 × 18 mm". */
const across = (...mm: (number | undefined)[]) =>
  `${mm.filter((v) => v !== undefined).map(sizeNumber).join(' × ')} ${t('components.unit.mm')}`;
/** A round thing, such as "Ø36 × 52 mm". */
const round = (...mm: (number | undefined)[]) => `Ø${across(...mm)}`;

/** The body in one line, which also tells components apart in a list. */
export function bodyText({ envelope: body }: Pick<ComponentDraft, 'envelope'>): string {
  return body.shape === 'cylinder' ? round(body.diameter_mm, body.length_mm) : across(body.length_mm, body.width_mm, body.height_mm);
}

/** From the shortest to the longest a component can stand, or none for one of a single length. */
export function rangeOf(spec: Pick<ComponentDraft, 'span'> | null | undefined): [number, number] | null {
  const span = spec?.span;
  return span?.shortest_mm === undefined ? null : [span.shortest_mm, span.longest_mm];
}

/** What a field for its length says, such as "75 to 110 mm, from eye to eye." */
export const rangeText = ([shortest, longest]: readonly [number, number]): string =>
  t('component.range', { shortest: sizeNumber(shortest), longest: sizeNumber(longest) });

/** Where a group's holes sit, such as "on a 25.4 mm circle". */
function layoutText(holes: ComponentHoles): string {
  if (holes.pitch_circle_mm !== undefined) return t('components.holes.onCircle', { size: across(holes.pitch_circle_mm) });
  if (holes.spacing_x_mm === undefined && holes.spacing_y_mm === undefined) return '';
  return t('components.holes.apart', { size: across(holes.spacing_x_mm, holes.spacing_y_mm) });
}

/** One line of the page that shows a component. */
export interface SizeLine {
  group: GroupId;
  /** What it measures, with what belongs to it in smaller print. None while the size is not known, or the component has none. */
  values: { value: string; detail: string }[];
  /** The component has it, though nobody knows its size. */
  unknown: boolean;
  /** The user measured it on the real component. */
  measured: boolean;
}

/** The groups the page shows as sizes, what a mount needs first. */
const SIZES = [
  'envelope',
  'span',
  'eyes',
  'rod',
  'mount',
  'shaft',
  'bearings',
  'boss',
  'flange',
  'bore',
  'hex',
  'rim',
  'mass',
] as const satisfies readonly GroupId[];

function valuesOf(spec: ComponentDraft, group: (typeof SIZES)[number]): SizeLine['values'] {
  const details = (...parts: (string | false | undefined)[]) => parts.filter(Boolean).join(', ');
  const { envelope, flange, boss, shaft, bore, rim, hex, bearings, span, eyes, rod, mount, mass } = spec;
  switch (group) {
    case 'envelope': {
      const sinks = envelope.sinks_mm && t('components.sinksBy', { size: across(envelope.sinks_mm) });
      return [{ value: bodyText(spec), detail: details(sinks || undefined) }];
    }
    case 'mount':
      return (mount?.holes ?? []).map((holes) => ({
        value: t('component.holes', { count: countOf(holes), what: screwOf(holes) }),
        detail: details(layoutText(holes), holes.diameter_mm !== undefined && round(holes.diameter_mm)),
      }));
    case 'shaft': {
      if (!shaft) return [];
      const flat = shaft.flat_mm && t('components.flatOf', { size: across(shaft.flat_mm) });
      const off = shaft.offset_mm && t('components.offBy', { size: across(shaft.offset_mm) });
      return [{ value: round(shaft.diameter_mm, shaft.length_mm), detail: details(t(`components.shaft.${shaft.side}`), flat || undefined, off || undefined) }];
    }
    case 'boss':
      return boss ? [{ value: round(boss.diameter_mm, boss.height_mm), detail: '' }] : [];
    case 'flange':
      return flange ? [{ value: across(flange.length_mm, flange.width_mm, flange.thickness_mm), detail: '' }] : [];
    case 'bore':
      return bore ? [{ value: round(bore.diameter_mm), detail: '' }] : [];
    case 'rim':
      return rim ? [{ value: round(rim.diameter_mm), detail: '' }] : [];
    case 'hex': {
      if (!hex) return [];
      const deep = hex.depth_mm && t('components.deep', { size: across(hex.depth_mm) });
      return [{ value: across(hex.across_mm), detail: details(t('components.hex.flats'), deep || undefined) }];
    }
    case 'bearings':
      return bearings ? [{ value: t('components.bearings.two', { size: bearings.size }), detail: t('components.bearings.sides') }] : [];
    case 'span': {
      if (!span) return [];
      const short = span.shortest_mm && t('components.span.down', { size: across(span.shortest_mm) });
      return [{ value: across(span.longest_mm), detail: details(t('components.span.middles'), short || undefined) }];
    }
    case 'eyes': {
      if (!eyes) return [];
      const tilt = eyes.tilt_deg && t('components.eyes.swings', { angle: sizeNumber(eyes.tilt_deg) });
      const value = t('component.holesPlain', { thread: eyes.thread });
      return [{ value, detail: details(round(eyes.hole_mm), t('components.eyes.wide', { size: across(eyes.width_mm) }), tilt || undefined) }];
    }
    case 'rod': {
      if (!rod) return [];
      const housing = rod.housing_mm && t('components.rod.inHousing', { size: round(rod.housing_mm) });
      const thread = rod.thread && (rod.depth_mm === undefined ? rod.thread : t('component.holesThreaded', { thread: rod.thread, depth: sizeNumber(rod.depth_mm) }));
      return [{ value: round(rod.diameter_mm), detail: details(housing || undefined, thread || undefined) }];
    }
    case 'mass':
      return mass ? [{ value: `${sizeNumber(mass.g)} ${t('components.unit.g')}`, detail: '' }] : [];
  }
}

/** One group of sizes in one line, such as "Ø36 × 52 mm", with `detail` also what belongs to it. A size nobody knows, and a thing the component has none of, say so. */
export function groupText(spec: ComponentDraft, group: SizeLine['group'] & (typeof SIZES)[number], detail = false): string {
  if (spec.unknown?.includes(group as ComponentFeature)) return t('components.notKnown');
  const values = valuesOf(spec, group);
  // Everything weighs something.
  if (values.length === 0) return t(group === 'mass' ? 'components.notKnown' : 'components.noHoles');
  return values.map((one) => (detail && one.detail !== '' ? `${one.value}, ${one.detail}` : one.value)).join('; ');
}

/**
 * The sizes of `spec`, one line each. What the component does not have is
 * left out, except the mounting holes: a mount needs to know that there are
 * none. Eyes are mounting holes too.
 */
export function sizeLines(spec: ComponentDraft): SizeLine[] {
  const hasEyes = Boolean(spec.eyes) || spec.unknown?.includes('eyes');
  return SIZES.map((group) => ({
    group,
    values: valuesOf(spec, group),
    unknown: spec.unknown?.includes(group as ComponentFeature) ?? false,
    measured: spec[group]?.measured ?? false,
  })).filter((line) => line.values.length > 0 || line.unknown || (line.group === 'mount' && !hasEyes));
}

/** The electrical data and the zones to keep free, each as a label with its value. */
export function electricalLines({ electrical }: ComponentDraft): { label: string; value: string }[] {
  if (!electrical) return [];
  const { min_voltage_v: min, max_voltage_v: max } = electrical;
  const range = min !== undefined && max !== undefined;
  return [
    ...(range ? [{ label: t('components.electrical.range'), value: `${sizeNumber(min)}–${sizeNumber(max)} ${t('components.unit.v')}` }] : []),
    ...FIELDS.electrical.flatMap(({ key, label, unit }) => {
      const value = electrical[key as 'kv'];
      if (value === undefined || !unit || (range && (key === 'min_voltage_v' || key === 'max_voltage_v'))) return [];
      return [{ label: t(label), value: `${sizeNumber(value)} ${t(unit)}` }];
    }),
  ];
}

export function zoneLines({ keep_out }: ComponentDraft): { label: string; value: string }[] {
  return (keep_out?.zones ?? []).map(({ zone, side, reach_mm, from_mm, to_mm }) => {
    const value = `${across(reach_mm)} ${t(`components.side.${side}`)}`;
    // The core fills in the end that is left out, so the line names only what the spec says.
    const ends = [
      ...(from_mm === undefined ? [] : [t('components.zones.fromHeight', { at: across(from_mm) })]),
      ...(to_mm === undefined ? [] : [t('components.zones.toHeight', { at: across(to_mm) })]),
    ];
    return { label: t('components.zoneFor', { what: t(`components.zone.${zone}`) }), value: [value, ...ends].join(', ') };
  });
}

/** What the source `key` is called: the maker's own files in the user's language, any other by its title. */
export function titleOf(key: string, source: Source): string {
  const own = sourceTitle(key);
  return own ? t(own.key, own.params) : source.title;
}

/** What the values rest on: each source once with the groups that cite it, and the groups that cite none. */
export function sourcesOf(spec: ComponentSpec): { cited: { key: string; title: string; source: Source; groups: string }[]; typed: string } {
  const names = (groups: readonly GroupId[]) => groups.map((g) => t(`components.group.${g}`)).join(', ');
  const cited = Object.entries(spec.sources ?? {}).map(([key, source]) => ({
    key,
    title: titleOf(key, source),
    source,
    groups: names(GROUPS.filter((g) => spec[g]?.cite?.includes(key))),
  }));
  return { cited, typed: names(GROUPS.filter((g) => spec[g] && !spec[g].cite?.length && !spec[g].measured)) };
}

// ---- The maker's files (F-403) -------------------------------------------------

const withUnit = (value: number | string, unit: MessageKey | null) =>
  typeof value === 'number' ? `${sizeNumber(value)}${unit === 'components.unit.degrees' ? '' : unit ? ' ' : ''}${unit ? t(unit) : ''}` : value;

const isCategory = (word: number | string): word is ComponentCategory => CATEGORIES.includes(word as ComponentCategory);

/** A value the files give for the form's field `name`, such as "14 mm" or "through the mount". */
export function valueText(name: string, value: number | string): string {
  if (name === 'category') return isCategory(value) ? t(`components.category.${value}`) : String(value);
  const [group, key] = [name.split('.')[0]!, name.split('.').at(-1)!];
  if (group === 'mount') return withUnit(value, key === 'count' ? null : key === 'first_deg' ? 'components.unit.degrees' : 'components.unit.mm');
  const field = FIELDS[group as keyof typeof FIELDS]?.find((f) => f.key === key);
  const choice = field?.options?.find((o) => o.value === value);
  return choice?.label ? t(choice.label) : withUnit(value, field?.unit ?? null);
}

/** The words of a datasheet that hold a value, with their page. */
const quoteText = ({ page, quote }: DatasheetPlace) => t('components.files.fromPage', { page: String(page), quote });

/** Where a value of the files stands, such as "3D model and page 2", or the page with its words when the datasheet alone has it. */
export function originText({ measured, places }: FileOffer): string {
  const pages = [...new Set(places.map((place) => place.page))].sort((a, b) => a - b);
  if (pages.length === 0) return t(measured ? 'components.files.fromModel' : 'components.files.usual');
  const list = new Intl.ListFormat(locale(), { type: 'conjunction' }).format(pages.map((page) => t('components.files.page', { page: String(page) })));
  if (measured) return t('components.files.fromBoth', { pages: list });
  return pages.length === 1 ? quoteText(places[0]!) : list;
}

/** Every place the datasheet says a value, with its words, one line each. */
export const quotesOf = ({ places }: FileOffer): string =>
  places.map(quoteText).join('\n');

/** One side of a STEP file, by what sits on it, such as "4 holes, shaft". */
export function sideText(side: MeasuredSide): string {
  const holes = side.holes.reduce((sum, group) => sum + countOf(group as ComponentHoles), 0);
  const about = [
    holes === 0 ? t('components.files.sideNoHoles') : t(holes === 1 ? 'components.files.sideHole' : 'components.files.sideHoles', { count: String(holes) }),
    ...(side.shaft?.side === 'mount' ? [t('components.files.sideShaft')] : []),
  ];
  return about.join(', ');
}

/** What the datasheet says and the form has no field for: each with its place. */
export function looseLines(loose: ComponentFilesView['loose']): { label: string; value: string; place: string }[] {
  return loose.map(({ fact, value, place }) => ({
    label: FACT_WORDS[fact].map((key) => t(key)).join(', '),
    value: fact === 'category' ? valueText('category', value) : withUnit(value, factUnit(fact)),
    place: quoteText(place),
  }));
}
