// A part that is too big for the printer and prints in pieces (F-803;
// docs/architecture.md, "Split parts"): which parts are pieces of which one,
// in what order they are listed, which of them the view draws, and why a part
// cannot be split now. The core cuts the part, joins the pieces and numbers
// them. Here the pieces are only told apart from the part they make up.
import type { CheckResult, PartView, PreviewView } from './core';
import type { CoreState } from './core-state.svelte';
import type { MessageKey } from './i18n/index.svelte';
import type { ModeId } from './modes';
import { isMade } from './references';
import type { View } from './view.svelte';

type Parts = readonly PartView[];

/** Whether `part` prints in pieces, which go to the plate in its place. */
export const inPieces = (part: PartView | undefined | null): boolean => (part?.printed_as?.length ?? 0) > 0;

/** Whether the part `id` prints in pieces. */
export const printsInPieces = (core: CoreState, id: string): boolean => inPieces(core.parts.find((part) => part.id === id));

/** The part that `id` is a piece of, or that its pin or key joins the pieces of. A part that is no piece is its own. */
export const wholeOf = (parts: Parts, id: string): string => parts.find((part) => part.id === id)?.piece?.of ?? id;

/** What prints for `whole`: its pieces in the order of their numbers, then the loose pins and keys between them. */
export function printedFor(parts: Parts, whole: string): PartView[] {
  const last = Number.MAX_SAFE_INTEGER;
  return parts.filter(({ piece }) => piece?.of === whole).sort((a, b) => (a.piece?.number ?? last) - (b.piece?.number ?? last));
}

/** The parts that stand for themselves: all but the pieces and what joins them. */
export const wholeParts = (parts: Parts): PartView[] => parts.filter(({ piece }) => piece === undefined);

/** The parts as the project tree lists them: what each one prints as comes right below it. */
export function listedParts(parts: Parts): PartView[] {
  const listed = wholeParts(parts).flatMap((part) => [part, ...printedFor(parts, part.id)]);
  // A piece whose whole part the core does not name shows all the same.
  return [...listed, ...parts.filter((part) => !listed.includes(part))];
}

/** `part` with all that prints for it: its eye hides them together. */
export const withPieces = (parts: Parts, part: string): string[] => [part, ...printedFor(parts, part).map(({ id }) => id)];

/**
 * The fields of a part's file that say where it is cut, and of a piece whose
 * piece it is and which one (`acw-app/src/preview.rs`). What joins two pieces
 * has no number.
 */
const CUT = 'split.';
const PIECE_OF = 'piece.of';
const PIECE_NUMBER = 'piece.number';

/** What a waiting change adds as pieces of a part, and as the loose pins and keys between them. */
function comingPieces(change: Pick<PreviewView, 'parts'> | null): { part: string; loose: boolean }[] {
  const says = (fields: PreviewView['parts'][number]['fields'], name: string) => fields.some(({ field, after }) => field === name && after !== null);
  return (change?.parts ?? []).filter(({ fields }) => says(fields, PIECE_OF)).map(({ part, fields }) => ({ part, loose: !says(fields, PIECE_NUMBER) }));
}

/**
 * The pieces of all parts and what joins them, those of a waiting change
 * included. They fill the room of their part, so the view never moves for
 * them by itself.
 */
export function allPieces(parts: Parts, change: Pick<PreviewView, 'parts'> | null): Set<string> {
  return new Set([...parts.filter(({ piece }) => piece !== undefined).map(({ id }) => id), ...comingPieces(change).map(({ part }) => part)]);
}

/** What a waiting change does to the cuts of each part: `true` where it cuts it, `false` where it makes it whole again. */
function cutBy(change: Pick<PreviewView, 'parts'> | null): Map<string, boolean> {
  const cuts = (change?.parts ?? []).map(({ part, fields }) => [part, fields.filter(({ field }) => field.startsWith(CUT))] as const);
  return new Map(cuts.filter(([, fields]) => fields.length > 0).map(([part, fields]) => [part, fields.some(({ after }) => after !== null)]));
}

/** Whether a waiting change cuts a part, or puts one together again: it shows in Design mode alone. */
export const changesSplit = (change: Pick<PreviewView, 'parts'>): boolean => cutBy(change).size > 0;

/**
 * The parts the view leaves out, since others show in their place. A split
 * part and its pieces fill the same room. In Design mode the pieces show
 * where the user looks at them, `shown`, or a waiting change cuts the part
 * anew, and the whole part everywhere else. A loose pin lies at its own
 * origin, so it shows only while it is `picked`. In the other modes the
 * whole part stands for its pieces, and so it does until one of them is
 * among the parts that are `drawn`.
 */
export function leftOut(
  mode: ModeId,
  parts: Parts,
  shown: ReadonlySet<string>,
  picked: string | null,
  change: Pick<PreviewView, 'parts'> | null = null,
  drawn: ReadonlySet<string> | null = null,
): Set<string> {
  const cut = cutBy(change);
  const ready = (whole: string) => drawn === null || parts.some(({ id, piece }) => piece?.of === whole && piece.number !== undefined && drawn.has(id));
  const asPieces = (whole: string) => mode === 'design' && (cut.get(whole) ?? shown.has(whole)) && ready(whole);
  const out = parts.filter((part) => {
    if (part.piece === undefined) return inPieces(part) && asPieces(part.id);
    return !asPieces(part.piece.of) || (part.piece.number === undefined && part.id !== picked);
  });
  // The pieces that a waiting change makes stand at no place, and its pins nowhere.
  const coming = comingPieces(change).filter(({ loose }) => loose || mode !== 'design');
  return new Set([...out.map(({ id }) => id), ...coming.map(({ part }) => part)]);
}

/** The parts of the project that are split, and the one in view, as {@link followPieces} last saw them. */
interface Seen {
  folder: string | null;
  split: ReadonlySet<string>;
  picked: string | null;
}

/**
 * Shows the pieces of a part that was split just now, and of one whose piece
 * the user picks. A click on the whole part shows that one again. Returns
 * what it saw, for the next call.
 */
export function followPieces(core: CoreState, view: View, seen: Seen | null): Seen {
  const folder = core.project?.folder ?? null;
  const split = new Set(core.parts.filter(inPieces).map(({ id }) => id));
  const part = core.partInView;
  const picked = part?.id ?? null;
  // Another project opens with its parts whole.
  if (seen?.folder !== folder) view.inPieces.clear();
  else for (const id of split) if (!seen.split.has(id)) view.inPieces.add(id);
  if (part && seen?.picked !== picked) {
    if (part.piece) view.inPieces.add(part.piece.of);
    else if (seen?.folder === folder && seen.split.has(part.id)) view.inPieces.delete(part.id);
  }
  return { folder, split, picked };
}

/** Whether a finding says that the part does not fit its printer. */
export const isTooBig = ({ check, status }: CheckResult): boolean => check === 'build_volume' && status === 'fail';

/** What the checks say of the size of the part `id`: `null` until they know. */
function tooBig(core: CoreState, id: string): boolean | null {
  const checks = core.checks.find((row) => row.part === id);
  const size = checks?.results.find(({ check }) => check === 'build_volume');
  return size === undefined ? null : isTooBig(size);
}

/** Whether the part `id` fits its printer once it lies another way than now (F-506). */
const fitsTurned = (core: CoreState, id: string): boolean => core.checks.find((row) => row.part === id)?.orientation.ways.some((way) => way.fits) ?? false;

/**
 * Why the split of the part `id`, or of the one it is a piece of, is no use
 * now, or `null` when it is. A part that is split already can be cut anew once
 * a piece is too big, as after a change of its printer.
 */
export function whyNotSplit(core: CoreState, id: string): MessageKey | null {
  const whole = core.parts.find((part) => part.id === wholeOf(core.parts, id));
  if (!whole || !isMade(whole)) return 'split.whyNotMade';
  if (!whole.made_for?.target) return 'split.whyNoTarget';
  if (inPieces(whole)) {
    const sizes = whole.printed_as!.map((piece) => tooBig(core, piece));
    if (sizes.includes(true)) return null;
    return sizes.includes(null) ? 'split.whyChecking' : 'split.whyDone';
  }
  const size = tooBig(core, whole.id);
  if (size === null) return 'split.whyChecking';
  if (!size) return 'split.whyFits';
  return fitsTurned(core, whole.id) ? 'split.whyTurn' : null;
}
