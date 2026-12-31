// Build plates with several parts (F-511, docs/architecture.md, "Several
// parts on one plate"): which plate the user opened, which piece on it they
// picked, and how the window words a plate. The core says what lies where,
// what is in its way and how many pieces are still to print; this file only
// sorts and words it. Names show as text (F-810).
import type { BuildPlateView, PartPieces, PieceId, PieceView, PlateSlicing, SlicedPart, ToolWarning } from './core';
import type { CoreState } from './core-state.svelte';
import { listed } from './fits';
import { locale, t, type MessageKey } from './i18n/index.svelte';
import { partName } from './names.svelte';
import { isBare } from './slicing';
import type { View } from './view.svelte';

/** Names a plate where a part's id could stand too, such as in what is being exported. No id holds a colon. */
export const plateKey = (plate: number): string => `plate:${plate}`;

/** Names a piece among all of them, such as for its body in the scene. */
export const pieceKey = ({ part, copy }: PieceId): string => `${part}|${copy}`;

export const samePiece = (a: PieceId | null, b: PieceId | null): boolean => a !== null && b !== null && pieceKey(a) === pieceKey(b);

/** Which pieces lie on `plate`, wherever they lie there. */
export const piecesKey = (plate: BuildPlateView): string => plate.pieces.map(pieceKey).sort().join(' ');

/** Whether a piece of `part` lies on `plate`. */
export const holds = (plate: BuildPlateView, part: string): boolean => plate.pieces.some((piece) => piece.part === part);

/** Each part on `plate` once, in the plate's order, with how often it lies there. */
export function partsOn({ pieces }: BuildPlateView): { part: string; count: number }[] {
  const parts = [...new Set(pieces.map((piece) => piece.part))];
  return parts.map((part) => ({ part, count: pieces.filter((piece) => piece.part === part).length }));
}

/** The plate with the number `number`. */
export function plateNumbered(core: CoreState, number: number | null): BuildPlateView | null {
  return core.buildPlates.plates.find((plate) => plate.number === number) ?? null;
}

/** The plate the user opened by its number, unless a part in view lies elsewhere. */
export function pickedPlate(core: CoreState, view: View): BuildPlateView | null {
  const plate = plateNumbered(core, view.plate);
  if (!plate) return null;
  const inView = core.partInView;
  return inView === null || holds(plate, inView.id) ? plate : null;
}

/** The first plate with a piece of `part`. */
export function plateHolding(core: CoreState, part: string): BuildPlateView | null {
  return core.buildPlates.plates.find((plate) => holds(plate, part)) ?? null;
}

/** The piece on `plate` that its bar acts on: the one clicked, else the first of the part in view. */
export function pickedPiece(core: CoreState, view: View, plate: BuildPlateView | null): PieceView | null {
  const part = core.partInView?.id;
  const own = plate?.pieces.filter((piece) => piece.part === part) ?? [];
  return own.find((piece) => samePiece(piece, view.piece)) ?? own[0] ?? null;
}

/** How many pieces of `part` there are to print, or `null` for a part that is made for nothing. */
export function piecesOf(core: CoreState, part: string): PartPieces | null {
  return core.buildPlates.parts.find((pieces) => pieces.part === part) ?? null;
}

/** How many pieces of a part neither came out of the printer nor lie on a plate. */
export function openPieces({ needed, printed, on_plates }: PartPieces): number {
  return Math.max(0, needed - printed - on_plates);
}

/** Whether all that is left to print of `part` lies on plates: their list has the part then. */
export function allOnPlates(core: CoreState, part: string): boolean {
  const pieces = piecesOf(core, part);
  return pieces !== null && pieces.on_plates > 0 && openPieces(pieces) === 0;
}

/** The lowest number no plate has. */
export function freePlate(core: CoreState): number {
  const taken = new Set(core.buildPlates.plates.map(({ number }) => number));
  let number = 1;
  while (taken.has(number)) number += 1;
  return number;
}

/** The other plates a piece on `plate` may move to: made for the same printer and material, and not locked. */
export function platesBeside(core: CoreState, plate: BuildPlateView): BuildPlateView[] {
  const made = JSON.stringify(plate.target);
  return core.buildPlates.plates.filter((other) => other.number !== plate.number && !other.locked && JSON.stringify(other.target) === made);
}

/** A piece by its part's name, with its number where there is more than one. */
export function pieceName({ part, copy }: PieceId, core: CoreState): string {
  const pieces = piecesOf(core, part);
  const several = pieces !== null && Math.max(pieces.needed, pieces.on_plates) > 1;
  return several ? t('plates.piece', { part: partName(part), copy }) : partName(part);
}

/** "1 piece" or "5 pieces". */
export function pieceCount(count: number): string {
  return count === 1 ? t('plates.onePiece') : t('plates.pieces', { count });
}

/** One thing that is wrong on a plate, in words. `stops` tells what keeps it from printing from what the user may leave. */
export interface PlateNote {
  text: string;
  stops: boolean;
}

/** What is wrong on `plate`, each pair of pieces once. */
export function plateNotes(plate: BuildPlateView, core: CoreState): PlateNote[] {
  const notes = new Map<string, PlateNote>();
  for (const piece of plate.pieces) {
    const name = pieceName(piece, core);
    if (piece.pose === null && plate.printable === false) notes.set(piece.part, { text: t('plates.way.nothing', { part: partName(piece.part) }), stops: true });
    for (const { what, piece: other } of piece.in_the_way) {
      const pair = other ? [pieceKey(piece), pieceKey(other)].sort().join(' ') : pieceKey(piece);
      const key = `${what} ${pair}`;
      if (notes.has(key)) continue;
      notes.set(key, { text: t(`plates.way.${what}`, { piece: name, other: other ? pieceName(other, core) : '' }), stops: what !== 'too_near' });
    }
  }
  return [...notes.values()].sort((a, b) => Number(b.stops) - Number(a.stops));
}

/** How far something moves on a plate, in words: "2.9 mm to the left and 48.3 mm to the back". */
export function wayOnPlate([x, y]: [number, number]): string {
  const number = new Intl.NumberFormat(locale(), { maximumFractionDigits: 1 });
  const along = (by: number, back: MessageKey, on: MessageKey) => {
    const mm = number.format(Math.abs(by));
    return mm === '0' ? [] : [t(by < 0 ? back : on, { mm })];
  };
  return listed([...along(x, 'plates.toLeft', 'plates.toRight'), ...along(y, 'plates.toFront', 'plates.toBack')]);
}

/** What to do about one part that the slicer moves by `by_mm` to where the printer cannot print all of it: move it back there. */
export const moveBackNote = ([x, y]: [number, number]): string => t('export.slicerMoves', { way: wayOnPlate([-x, -y]) });

/**
 * What the slicer does with the places on `plate` when it opens its file, or
 * `null` when it leaves them (F-509). `blocks` tells a move that puts a piece
 * where the printer cannot print. None for a plate that cannot print as it
 * lies here, since it gives no file.
 */
export function slicerMoveNote({ in_slicer: there, pieces, printable }: BuildPlateView, core: CoreState): { text: string; blocks: boolean } | null {
  if (!there || printable === false) return null;
  const way = wayOnPlate(there.move_mm);
  if (there.in_the_way.length === 0) return { text: t('plates.slicerMoves', { way }), blocks: false };
  // A piece alone goes to the middle wherever it lies here.
  if (pieces.length === 1) return { text: moveBackNote(there.move_mm), blocks: true };
  return { text: t('plates.slicerBlocks', { way, pieces: listed(there.in_the_way.map((piece) => pieceName(piece, core))) }), blocks: true };
}

/** What to do about supports in the slicer's own window, and how, where there is more to say than to turn them on. */
export interface SupportNote {
  text: string;
  how: string | null;
}

/**
 * The note for a file with several `pieces`, where some need supports. The
 * file carries no settings (F-509), and pieces that need none may lie nearer
 * to each other than supports reach: with supports on for the whole plate,
 * these grow into the next piece, or into a hole whose fit a test piece is
 * for. So it names the pieces to turn them on for, unless that is all of them.
 * A slicer lists each copy of a part by itself, so it says how many there are.
 */
export function supportNote(pieces: { name: string; supports: boolean | null }[]): SupportNote | null {
  const copies = new Map<string, number>();
  const needy = pieces.filter(({ supports }) => supports);
  for (const { name } of needy) copies.set(name, (copies.get(name) ?? 0) + 1);
  if (needy.length === 0) return null;
  if (needy.length === pieces.length) return { text: t('checks.supports'), how: null };
  const named = [...copies].map(([name, count]) => (count === 1 ? name : t('plates.copies', { part: name, count })));
  return { text: t('plates.supports', { parts: listed(named) }), how: t('plates.supportsHow') };
}

/** The note for `plate`; none while a check of a part on it waits. */
export const plateSupportNote = ({ supports, pieces }: BuildPlateView): SupportNote | null =>
  supports ? supportNote(pieces.map((piece) => ({ name: partName(piece.part), supports: piece.supports }))) : null;

/**
 * Which parts of a sliced `plate` need supports and got none, in words, or
 * `null`. The slicer says how much support the plate has, not under which
 * part, so each part's own print says it where others have some.
 */
export function plateBareNote(core: CoreState, { pieces }: BuildPlateView, sliced: SlicedPart | null): string | null {
  const needy = [...new Set(pieces.filter(({ supports }) => supports).map(({ part }) => part))];
  const alone = (part: string) => core.slicing.parts.find((row) => row.part === part)?.sliced ?? null;
  const bare = isBare(true, sliced) ? needy : needy.filter((part) => sliced !== null && isBare(true, alone(part)));
  return bare.length > 0 ? t('plates.bare', { parts: listed(bare.map(partName)) }) : null;
}

/** The parts `arrange_plates` found no plate for. */
export function leftOver(measure: Record<string, unknown>): string | null {
  const left = Array.isArray(measure.left) ? (measure.left as { part: string }[]) : [];
  return left.length === 0 ? null : t('plates.left', { parts: listed(left.map(({ part }) => partName(part))) });
}

/** Whether the pieces on an exported plate lie nearer to each other than a slicer puts them. */
export const piecesTooNear = (warnings: ToolWarning[]): ToolWarning | null => warnings.find(({ code }) => code === 'PIECES_TOO_NEAR') ?? null;

/** What the slicer says of `plate`. */
export function plateSlicing(core: CoreState, plate: number): PlateSlicing | null {
  return core.slicing.plates.find((row) => row.plate === plate) ?? null;
}
