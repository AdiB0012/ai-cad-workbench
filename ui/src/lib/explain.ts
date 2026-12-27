// The window's words for why a value is what it is (F-208, NF-19). The core
// puts the answer together from the project's own records, without a model
// (`explain_value`); this file only words it. Reasons, names and the titles
// of sources come from the project and the core's tables and show as text
// (F-810).
import type { Explanation, GivenReason, HistoryEntry, NumberTerm, ParameterBehind, SetBy, UsedFit, WorkedNumber } from './core';
import { capitalised, fitKind, fitOrigin, mm, sizeName } from './fits';
import { isMessageKey, locale, t } from './i18n/index.svelte';
import { writtenAt } from './intent';

/** A number in the unit its name ends with: `45°`, `0.84 mm`. */
export function sizeText(name: string, value: number): string {
  if (!name.endsWith('_deg')) return `${mm(value)} mm`;
  return `${new Intl.NumberFormat(locale(), { maximumFractionDigits: 2 }).format(value)}°`;
}

/** What a number is called: a size of a feature, or the limit of a check. */
export function numberName(name: string): string {
  const own = `why.number.${name}`;
  return isMessageKey(own) ? t(own) : sizeName(name);
}

/** What a part of a number stands for, such as "hole shrink". */
export function termName(what: string): string {
  const key = `why.term.${what}`;
  return isMessageKey(key) ? t(key) : what;
}

/** One term of a sum, with its sign when another one stands before it. */
function term(name: string, { what, times = 1, value_resolved }: NumberTerm, first: boolean): string {
  const often = Math.abs(times);
  const factor = often === 1 ? '' : `${new Intl.NumberFormat(locale()).format(often)} × `;
  const sign = times < 0 ? '− ' : first ? '' : '+ ';
  return `${sign}${factor}${sizeText(name, value_resolved)} ${termName(what)}`;
}

/** A number with its name, such as "Ø 4.404 mm", and how it comes about. */
export function numberLine({ name, value_resolved, from = [] }: WorkedNumber): { number: string; from: string } {
  const number = `${numberName(name)} ${sizeText(name, value_resolved)}`;
  const [only, ...more] = from;
  if (only === undefined) return { number, from: '' };
  // A value taken as it is has no sum to show.
  if (more.length === 0 && (only.times ?? 1) === 1) return { number, from: termName(only.what) };
  return { number, from: `= ${from.map((one, i) => term(name, one, i === 0)).join(' ')}` };
}

/** What sized the feature, such as "Heat-insert hole, M3x5.7". */
export function ruleLine({ rule, standard_part }: Explanation): string | null {
  if (rule === undefined) return null;
  const own = `why.rule.${rule}`;
  const kind = isMessageKey(own) ? t(own) : fitKind(rule);
  return capitalised(standard_part === undefined ? kind : `${kind}, ${standard_part}`);
}

/** A row of the fit table: what it holds, what a hole of this size takes from it, and what stands in for a value the coupon has not measured. */
export function fitLine({ value, table_mm, per_side_mm, at_mm, not_measured }: UsedFit): string {
  const words = { row: capitalised(termName(value)), table: mm(table_mm), here: mm(per_side_mm), at: mm(at_mm ?? 0) };
  const line = t(at_mm === undefined ? 'why.fit.row' : 'why.fit.rowAt', words);
  return not_measured === undefined ? line : `${line}. ${t(`calibration.standIn.${not_measured}`)}`;
}

/** Where the fit comes from: published defaults, the user's coupon or prints, or this feature's own correction. */
export function fitFrom({ fit_source, corrected }: Explanation): string | null {
  if (fit_source === undefined) return null;
  return t(corrected ? 'why.fit.own' : `why.fit.${fitOrigin(fit_source)}`);
}

/** How a snap fit's arm bends, which decides its thickness. */
export function hookLine({ hook }: Explanation): string | null {
  if (!hook) return null;
  const strain = new Intl.NumberFormat(locale(), { maximumFractionDigits: 2 }).format(hook.strain_pct);
  return t(hook.repeated ? 'why.hookRepeated' : 'why.hookOnce', { strain });
}

/** An expression and what it comes to, such as "plate_t / 2 = 2.50 mm"; a plain number as it is written. */
export function writtenLine({ written, value_resolved, unit }: Pick<ParameterBehind, 'value_resolved' | 'unit'> & { written?: string }): string {
  if (written === undefined) return '';
  // `5 mm` says it all, and so does a word such as `loose`.
  if (value_resolved === undefined || /^[-\d.]+ ?(mm|deg)?$/.test(written)) return written;
  const plain = new Intl.NumberFormat(locale(), { maximumFractionDigits: 3 }).format(value_resolved);
  return `${written} = ${unit === 'mm' ? `${mm(value_resolved)} mm` : unit === 'deg' ? `${plain}°` : plain}`;
}

/** Who set a value and when, such as "You set it · Dec 26, 2026, 10:12 AM". */
export function setByLine({ by, at, made_parameter }: SetBy, timeZone?: string): string {
  return t(`why.${made_parameter ? 'made' : 'set'}.${by}`, { when: writtenAt(at, locale(), timeZone) });
}

/** Who wrote a reason and when. */
export function reasonBy({ by, at }: GivenReason, timeZone?: string): string {
  return t(by === 'ai' ? 'intent.byAi' : 'intent.byUser', { when: writtenAt(at, locale(), timeZone) });
}

/** The step that set a value, as the History tab lists it. */
export function stepOf(entries: readonly HistoryEntry[], { at }: SetBy): HistoryEntry | undefined {
  return [...entries].reverse().find((entry) => entry.kind === 'change' && entry.at === at && entry.undone === null && !entry.lost);
}

/** Where the numbers were published, each title once. */
export function sourcesOf({ numbers = [], fits = [] }: Explanation): string[] {
  const terms = numbers.flatMap(({ from = [] }) => from);
  return [...new Set([...terms, ...fits].flatMap(({ sources = [] }) => sources))];
}
