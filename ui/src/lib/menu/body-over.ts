// The form that lays a smooth body of the user's own over an imported model
// (F-704, F-101; docs/architecture.md, "Files brought in"): what it starts
// with, and the one call of `add_body_over` it makes. The core looks at the
// model and works out every number the user leaves out (AD-04).
import type { EditCall, EditResult, FeatureView, InputValue } from '../core/types';
import { quantityValue } from '../edit/fields';
import { locale, t } from '../i18n/index.svelte';

/** What a hollow body leaves open, as the tool names it. */
export const OPENINGS = ['under', 'start', 'end'] as const;
export type Opening = (typeof OPENINGS)[number];

/** The way the sections follow each other. Without one it is the model's longest side. */
export const ALONG = ['', 'X', 'Y', 'Z'] as const;

/** The wall of a printed cover the form starts with, in mm: four lines of a 0.4 mm nozzle. */
const WALL = '1.6';

/** The form says what helps where the body lies farther from the model than this many of its smallest details. */
const FAR = 2;

export interface OverValues {
  /** A length or an expression. Empty for a solid body. */
  wall_mm: string;
  under: 'flat' | 'model';
  flat_at_mm: string;
  /** The openings the user ticked, or `null` for those the form starts with. */
  open: readonly Opening[] | null;
  along: (typeof ALONG)[number];
  from_mm: string;
  to_mm: string;
  every_mm: string;
  detail_mm: string;
  mirrored: boolean;
  undercuts: boolean;
  id: string;
  intent: string;
}

/** The fields that take a plain length: the model is looked at once, so a parameter could not move the body later. */
export const LENGTHS = ['flat_at_mm', 'from_mm', 'to_mm', 'every_mm', 'detail_mm'] as const;
export type LengthField = (typeof LENGTHS)[number];

/** How high the underside of `model` lies, where its own values say so: it stands on the part's XY plane by its underside. */
function standsAt({ inputs }: FeatureView): string {
  const on = inputs.on as { plane?: string; offset_mm?: InputValue } | undefined;
  // One that goes in, instead of standing out, has its top there.
  if (on?.plane !== 'XY' || inputs.origin !== 'base' || inputs.reverse === true) return '';
  const [plane, above] = [on.offset_mm ?? 0, inputs.offset_mm ?? 0];
  return typeof plane === 'number' && typeof above === 'number' ? String(Math.round((plane + above) * 100) / 100) : '';
}

/** The first of `body`, `body2` and so on that no feature is called or starts with: a body's sections and its shell are called after it. */
function freeBody(features: readonly FeatureView[]): string {
  const taken = (id: string) => features.some((f) => f.id === id || f.id.startsWith(`${id}_`));
  let id = 'body';
  for (let n = 2; taken(id); n += 1) id = `body${n}`;
  return id;
}

/** What the form starts with over `model`, and what a field has that the user has not touched. */
export function startOver(typed: Partial<OverValues>, model: FeatureView, features: readonly FeatureView[], intent: string): OverValues {
  return {
    wall_mm: WALL,
    under: 'flat',
    flat_at_mm: standsAt(model),
    open: null,
    along: '',
    from_mm: '',
    to_mm: '',
    every_mm: '',
    detail_mm: '',
    mirrored: true,
    undercuts: false,
    id: freeBody(features),
    intent,
    ...typed,
  };
}

/** Whether the body gets a flat underside. One that runs along Z stands on its end instead. */
export const isFlat = ({ under, along }: OverValues): boolean => under === 'flat' && along !== 'Z';

export const isHollow = ({ wall_mm }: OverValues): boolean => wall_mm.trim() !== '';

/** The openings the form offers, and those of them that are ticked. */
export function openingsOf(values: OverValues): { opening: Opening; ticked: boolean }[] {
  const ticked = values.open ?? [isFlat(values) ? 'under' : 'end'];
  return OPENINGS.filter((opening) => opening !== 'under' || isFlat(values)).map((opening) => ({ opening, ticked: ticked.includes(opening) }));
}

/** The length typed as `text`: `null` for none, and `undefined` for a text that is no plain number. */
export function lengthIn(text: string): number | null | undefined {
  if (text.trim() === '') return null;
  const value = quantityValue(text.replace(/\s*mm\s*$/, ''));
  return typeof value === 'number' ? value : undefined;
}

/** The call for `model` of `part`, with `parameters` the names an expression may use, or `null` while something it needs is missing. */
export function overCall(values: OverValues, part: string, model: string, parameters: readonly string[]): EditCall | null {
  const [id, intent] = [values.id.trim(), values.intent.trim()];
  const flat = isFlat(values);
  const used = LENGTHS.filter((field) => field !== 'flat_at_mm' || flat);
  const lengths = Object.fromEntries(used.map((field) => [field, lengthIn(values[field])]));
  if (id === '' || intent === '' || Object.values(lengths).includes(undefined) || (flat && lengths.flat_at_mm === null)) return null;
  const hollow = isHollow(values);
  const open = openingsOf(values).flatMap(({ opening, ticked }) => (ticked ? [opening] : []));
  if (hollow && open.length === 0) return null;
  return {
    tool: 'add_body_over',
    input: {
      part,
      id,
      intent,
      over: model,
      // What each leaves out is what the tool takes by itself.
      ...(values.along !== '' && { along: values.along }),
      ...Object.fromEntries(Object.entries(lengths).filter(([, length]) => length !== null)),
      ...(flat && values.undercuts && { undercuts: true }),
      ...(!values.mirrored && { mirrored: false }),
      ...(hollow && { wall_mm: quantityValue(values.wall_mm, parameters), open }),
    },
  };
}

/** What the core measured of the body: how it runs, what of the model it leaves out at its ends, how near it stays to the model, and what helps where that is far, or where the kernel could not make it hollow. */
export function overLines({ ok, measure, error }: EditResult): string[] {
  if (error?.code === 'KERNEL_FAILED' && error.feature?.endsWith('_hollow')) return [t('over.thinner')];
  const m = measure as Partial<Record<'section_count' | 'from_mm' | 'to_mm' | 'every_mm' | 'left_out_mm' | 'detail_mm' | 'off_mm' | 'most_off_mm' | 'most_off_at_mm', number>>;
  if (!ok || typeof m.section_count !== 'number') return [];
  const number = new Intl.NumberFormat(locale(), { maximumFractionDigits: 1, useGrouping: false });
  const said = (value: number | undefined) => number.format(value ?? 0);
  const axis = String(measure.along);
  return [
    t('over.runs', { axis, from: said(m.from_mm), to: said(m.to_mm), count: String(m.section_count) }),
    // An end that moves in by less than the way between two sections is the round of a nose.
    ...((m.left_out_mm ?? 0) > (m.every_mm ?? Infinity) ? [t('over.shorter', { left: said(m.left_out_mm) })] : []),
    t('over.off', { off: said(m.off_mm), most: said(m.most_off_mm), axis, at: said(m.most_off_at_mm) }),
    ...((m.most_off_mm ?? 0) > FAR * (m.detail_mm ?? Infinity) ? [t('over.far')] : []),
  ];
}
