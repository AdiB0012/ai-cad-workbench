// A refused edit in plain words (F-107, F-214, NF-19): the place by its
// names, then what is wrong. The core gives what is wrong with a typed value
// as data, and the window words it. Any other refusal keeps the core's own
// sentence, which is English, with names in place of ids. The message as the
// assistant reads it is the tooltip.
import type { ToolError, Why } from './core/types';
import { fieldPlace, layoutPlace, steeringPlace } from './edit/describe';
import { failureText } from './fixes';
import { locale, t, type MessageKey } from './i18n/index.svelte';
import { fullName, nameOf, partName, readable } from './names.svelte';

/** A number of the core in the user's language, to the micrometre. */
function number(text: string): string {
  const value = Number(text);
  if (!Number.isFinite(value)) return text;
  return new Intl.NumberFormat(locale(), { maximumFractionDigits: 3, useGrouping: false }).format(value);
}

/** What is wrong with a value, in one or two sentences. */
export function whyText(why: Why): string {
  switch (why.kind) {
    case 'wrong_unit':
      return t(`refused.wrong_unit.${why.needs}`);
    case 'not_above_zero':
    case 'not_a_turn':
    case 'not_a_count':
      return t(`refused.${why.kind}`, { value: number(why.value) });
    case 'not_sides':
      return t('refused.not_sides', { least: why.least, most: why.most });
    case 'out_of_range':
      return t('refused.out_of_range', { least: number(why.least), most: number(why.most) });
    case 'angle_out_of_range':
      return t('refused.angle_out_of_range', { least: number(why.least), most: number(why.most) });
    case 'leans_too_far':
      return t(`refused.leans_too_far.${why.angle}`, { least: number(why.least), most: number(why.most) });
    case 'radius_too_large':
    case 'lock_too_large':
      return t(`refused.${why.kind}`, { largest: number(why.largest) });
    case 'lock_too_small':
      return t('refused.lock_too_small', { smallest: number(why.smallest) });
    case 'no_parameter':
    case 'taken':
    case 'upstream':
      return t(`refused.${why.kind}`, { name: why.name });
    case 'loop':
      return t('refused.loop', { names: why.names.join(' → ') });
    case 'not_a_choice':
      return t('refused.not_a_choice', { choices: why.choices.join(', ') });
    case 'plate_full':
    case 'plate_locked':
      return t(`refused.${why.kind}`, { plate: why.plate });
    case 'nothing_there':
      return t('refused.nothing_there', { along: why.along, at: number(why.at), detail: number(why.detail) });
    case 'no_underside':
      return t('refused.no_underside', { along: why.along, at: number(why.at), level: number(why.level) });
    case 'too_tight':
      return t('refused.too_tight', { along: why.along, at: number(why.at), wall: number(why.wall), detail: number(why.detail) });
    // A mirrored part, or a place of one (F-101). The first place of a part has the part's name.
    case 'follows':
      return t('refused.follows', { original: partName(why.original) });
    case 'has_image':
      return t('refused.has_image', { image: partName(why.image) });
    case 'both_sides':
      return t('refused.both_sides', { first: partName(why.first), second: partName(why.second) });
    case 'still_mirrored':
      return t('refused.still_mirrored', { place: partName(why.place), other: partName(why.other) });
    case 'mirrored_across':
      return t('refused.mirrored_across', { place: partName(why.place) });
    case 'lies_with':
      return t('refused.lies_with', { other: readable(why.other) });
    // A line traced on a blueprint, or a body along such lines (F-700, F-101).
    case 'other_view':
      return t(`refused.other_view.${why.needs}`);
    case 'turns_round':
      return t('refused.turns_round', { first: why.first, second: why.second });
    case 'no_line':
      return t(`refused.no_line.${why.edge}`);
    case 'several_lines':
      return t('refused.several_lines', { edge: t(`trace.edge.${why.edge}`), lines: why.lines.split(', ').map(readable).join(', ') });
    case 'lines_too_close':
      return t('refused.lines_too_close', { along: why.along, at: number(why.at), least: number(why.least) });
    case 'same_side':
      return t('refused.same_side', { first: readable(why.first), second: readable(why.second) });
    case 'section_beyond':
      return t('refused.section_beyond', { section: readable(why.section) });
    // A part that prints in pieces, or one of its pieces (F-803).
    case 'piece_of':
      return t('refused.piece_of', { whole: partName(why.whole) });
    case 'in_pieces':
      return t('refused.in_pieces', { pieces: why.pieces.map((piece) => partName(piece)).join(', ') });
    case 'cuts_no_more':
      return t('refused.cuts_no_more', { piece: partName(why.piece) });
    case 'bad_arguments':
      return t('refused.bad_arguments', { function: why.function });
    default:
      return t(`refused.${why.kind}` satisfies MessageKey);
  }
}

/**
 * The core's own sentence for the user: names in place of the ids of parts
 * and features, and no number of a requirement. An id without quotes counts
 * only with a `_` in it: `base` may be the word, `motor_mount` is none. The
 * name of a face, such as `motor_mount.end`, stays.
 */
export function plainMessage(message: string, part = ''): string {
  const name = (whole: string, id = whole) => nameOf(part, id) ?? whole;
  const named = message
    .replace(/ ?\((?:F|NF|D|UC|AC|AD)-\d+[^()]*\)/g, '')
    .replace(/"([a-z][a-z0-9_]*)"/g, name)
    .replace(/(?<![\w."[])[a-z][a-z0-9]*(?:_[a-z0-9]+)+(?![\w"[]|\.\w)/g, (id) => name(id))
    .trim();
  // A word of the tools at the start, such as `at_mm`, stays as it is.
  const sentence = /^\w*_/.test(named) ? named : named.charAt(0).toLocaleUpperCase(locale()) + named.slice(1);
  return /[.!?…]$/.test(sentence) ? sentence : `${sentence}.`;
}

/** What a tool takes beside a feature's fields: the part itself, all its changes, and its place in the list. */
const NO_FIELDS = ['part', 'set', 'move_after', 'suppressed'];

/**
 * The part, the feature and the field at fault, such as "Cover · Rib outline
 * · Width". An element of the skeleton is of no part: its field alone, such
 * as "At Y". Empty where the form holds one field only.
 */
function place({ tool, part, feature, field: named }: ToolError): string {
  // A split joint's `wall_mm` is a distance from the wall; that of a body is the wall itself.
  const field = (tool?.startsWith('add_body_over') || tool?.startsWith('add_traced_body')) && named === 'wall_mm' ? 'thickness_mm' : named;
  const placeOf = tool?.startsWith('set_steering') ? steeringPlace : layoutPlace;
  if (!part) return (field && placeOf(field)) || '';
  const name = feature ? fullName(part, feature) : partName(part);
  return field && !NO_FIELDS.includes(field) ? `${name} · ${fieldPlace(field)}` : name;
}

/** What went wrong, without the place unless the sentence names it. */
export function reasonText(error: ToolError): string {
  return error.why ? whyText(error.why) : plainMessage(error.bare ?? error.message, error.part);
}

/** The refusals whose own words name a step of the kernel or a face, and no value: guided recovery has a sentence for each. */
const FAILURES = ['KERNEL_FAILED', 'REF_NOT_FOUND', 'REF_AMBIGUOUS'];
const STOPPED = ['WORKER_CRASHED', 'LIMIT_EXCEEDED'];

/** What a deletion is refused with: the feature it names uses the one that was to go. */
const IN_USE = ['INVALID_INPUT', 'REF_NOT_FOUND', 'REF_AMBIGUOUS'];

/** Why an edit was refused, and where. */
export function refusalText(error: ToolError): string {
  if (error.tool?.startsWith('delete_feature') && error.part && error.feature && IN_USE.includes(error.code)) {
    return t('edit.refused', { message: t('refused.in_use', { user: fullName(error.part, error.feature) }) });
  }
  if (error.part && (STOPPED.includes(error.code) || (error.feature && FAILURES.includes(error.code)))) {
    const looked = error.code.startsWith('REF_') && error.reference ? ` ${t('refused.lookedFor', { reference: error.reference })}` : '';
    return t('edit.refused', { message: failureText(error, t) + looked });
  }
  const at = place(error);
  const reason = reasonText(error);
  return at ? t('edit.refusedAt', { place: at, reason }) : t('edit.refused', { message: reason });
}
