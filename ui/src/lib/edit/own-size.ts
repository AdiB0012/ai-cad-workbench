// A size of the saved model, changed where it stands on the model (F-107,
// F-109; docs/architecture.md, "Sizes on the model"): what holds it, what a
// new value sends, and how it reads. The call is the one the feature's form
// or the parameter list makes, so the history and the assistant see no
// difference (F-902). The core checks every value.
import type { EditCall, FeatureView, InputValue, ModelSize, ParameterView } from '../core/types';
import { numberName } from '../explain';
import { mm } from '../fits';
import { locale, t } from '../i18n/index.svelte';
import { fullName } from '../names.svelte';
import { describeOne } from './describe';
import { fieldText, inputAt, isExpr, quantityValue, setAt } from './fields';
import { sizeLabel, typedValue } from './parameters';
import { literal } from './slider';

/** One step of a dragged size, in mm, and the least it goes down to. */
export const DRAG_STEP_MM = 0.5;

/** A size beside what is picked, as the view shows it. */
export interface OwnSize extends ModelSize {
  /** Names it among those of the view. */
  id: string;
  part: string;
  /** The value its field holds; `null` for one the rules engine worked out, which has no field (F-503). */
  held: InputValue | null;
  /** The parameter that is all the field says, which a new value goes to when the user does not say otherwise. */
  parameter: ParameterView | null;
}

/** A call with what the history names it. */
export interface LabelledCall extends EditCall {
  label: string;
}

/** `size` of `part` with what its field holds now, or `null` when the window's model has no such field any more. */
export function ownSize(part: string, size: ModelSize, features: readonly FeatureView[], parameters: readonly ParameterView[]): OwnSize | null {
  const own = { ...size, part, id: `own:${part}:${size.feature}:${size.name}`, held: null, parameter: null };
  if (size.field === null) return own;
  const inputs = features.find((f) => f.id === size.feature)?.inputs;
  const held = inputs && inputAt(inputs, size.field);
  if (held === undefined || held === null) return null;
  const parameter = (isExpr(held) && parameters.find((p) => p.name === held.expr.trim())) || null;
  return { ...own, held, parameter };
}

/** What a size is called: as its field in the feature's form, or as "Why?" names one the app worked out. */
export function ownSizeName({ field, name }: Pick<OwnSize, 'field' | 'name'>): string {
  return field === null ? numberName(name) : sizeLabel({ field, axis: null, centred: false }, t);
}

/** What the view writes for a size: `4.00 mm`, `Ø 3.20 mm`, `R 5.00 mm`, `30°`, after the name of its parameter. */
export function ownSizeText({ name, unit, parameter }: Pick<OwnSize, 'name' | 'unit' | 'parameter'>, value: number): string {
  const number =
    unit === 'deg'
      ? t('preview.deg', { value: new Intl.NumberFormat(locale(), { maximumFractionDigits: 2 }).format(value) })
      : t('preview.mm', { value: mm(value) });
  if (parameter) return `${parameter.name} = ${number}`;
  if (/(^|[._])(d|diameter)_mm$/.test(name)) return `Ø ${number}`;
  return /(^|[._])(r|radius)_mm$/.test(name) ? `R ${number}` : number;
}

/** The text a field starts with: the number without its unit, or the expression as written. With `here`, a parameter's number. */
export function startText({ held, parameter, value }: OwnSize, here: boolean): string {
  if (!parameter) return held === null ? '' : fieldText(held);
  if (here) return String(Number(value.toFixed(6)));
  const number = literal(parameter.expression);
  return number ? String(number.value) : parameter.expression;
}

/** Whether `text` is a plain number, so that its unit stands beside the field. */
export const isNumber = (text: string): boolean => /^\s*[+-]?(?:\d+(?:[.,]\d*)?|[.,]\d+)\s*$/.test(text);

/** A number with the size's own unit, as in `7 mm`: the field takes it without. */
const WITH_UNIT = { mm: /^(.*\d[.,]?)\s*mm$/, deg: /^(.*\d[.,]?)\s*(?:deg|°)$/ };

/**
 * The call that gives `size` what `text` says: `set_parameter` for one that
 * is a parameter's, or `set_feature` for the feature alone, as with `here`.
 */
export function sizeCall(size: OwnSize, text: string, here: boolean, features: readonly FeatureView[], parameters: readonly ParameterView[]): LabelledCall | null {
  if (size.parameter && !here) {
    const { name, value: now } = size.parameter;
    const value = typedValue(text, now);
    return { tool: 'set_parameter', input: { name, value }, label: t('edit.setParameter', { name, value }) };
  }
  const feature = features.find((f) => f.id === size.feature);
  if (!feature || size.field === null) return null;
  const alone = WITH_UNIT[size.unit].exec(text.trim())?.[1];
  const value = quantityValue(alone !== undefined && isNumber(alone) ? alone : text, parameters.map((p) => p.name));
  const what = { feature: fullName(size.part, feature.id), field: ownSizeName(size), value: describeOne(size.field, value, size.part) };
  return {
    tool: 'set_feature',
    input: { part: size.part, id: feature.id, set: setAt(feature.inputs, size.field, value) },
    label: t('edit.setFeature', what),
  };
}

/** Whether a drag can change `size`: its face moves straight, and its field or its parameter is a plain number. */
export function draggable({ moves, unit, held, parameter }: OwnSize): boolean {
  if (moves === null || moves === 0 || unit !== 'mm') return false;
  return parameter ? parameter.error === null && literal(parameter.expression)?.unit === 'mm' : typeof held === 'number';
}

/**
 * The value of `size` once its face was dragged by `by` mm along its normal:
 * the next step of half a millimetre, or as it was. A size that is smaller
 * than a step goes no further down.
 */
export function draggedTo({ value, moves }: Pick<OwnSize, 'value' | 'moves'>, by: number): number {
  const wanted = value + by / (moves ?? 1);
  if (Math.abs(wanted - value) < DRAG_STEP_MM / 2) return value;
  return Math.max(Math.min(value, DRAG_STEP_MM), Math.round(wanted / DRAG_STEP_MM) * DRAG_STEP_MM);
}
