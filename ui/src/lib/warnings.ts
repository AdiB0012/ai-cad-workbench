// What the core adds to an edit that worked, in the user's words (F-900,
// F-501, NF-19): a note, such as a hole sized by a default fit table, or a
// warning, such as a loft that bulges. Neither is an error, so neither is
// red. Where the Checks tab has a row for it, the words are that row's. The
// core's own words, in English, are the tooltip.
import type { LayoutView, PartChecks, PartView, ToolWarning } from './core/types';
import { sizeNumber, unmeasuredText } from './component-text';
import { fitsDetail, fitsLabel, waitingDetail } from './fits';
import { isMessageKey, t } from './i18n/index.svelte';
import { featureName, isCutFace, partName, pathName, readable } from './names.svelte';
import { plainMessage } from './refusal';

/** One warning as the window shows it. */
export interface Note {
  /** `note` leaves the part as it is; `warn` asks for a look. */
  tone: 'note' | 'warn';
  label: string;
  text: string;
  /** What the core said. */
  said: string;
}

/** What the words of a warning go by: the model and the rows of the Checks tab. */
export interface Shown {
  checks: PartChecks[];
  parts: PartView[];
  layout: LayoutView | null;
}

/** What the project calls a slot of its layout. */
const slotName = (layout: LayoutView | null, id: string) => layout?.slots.find((slot) => slot.id === id)?.name ?? id;

export function warningNote(warning: ToolWarning, { checks, parts, layout }: Shown): Note {
  const { code, part = '', feature: id = '', reference = '', message = '' } = warning;
  const row = checks.find((c) => c.part === part);
  const names = { part: partName(part), feature: featureName(part, id), face: reference };
  const say = (tone: Note['tone'], label: string, text: string): Note => ({ tone, label, text, said: message });
  const swapped = code.startsWith('SWAP_') ? swapNote(warning, say) : null;
  if (swapped) return swapped;
  switch (code) {
    case 'FIT_UNCALIBRATED': {
      const flag = row?.fits;
      if (!flag || !flag.features.includes(id)) return say('note', t('fits.label.default'), t('warning.fits.text'));
      return say('note', fitsLabel(flag), fitsDetail(flag, parts.find((p) => p.id === part), row.made_for));
    }
    case 'CORRECTION_WAITS': {
      const waiting = row?.waiting_corrections.find((w) => w.feature === id);
      return say('note', t('fits.label.waiting'), waiting ? waitingDetail(part, waiting) : t('warning.waits.text', names));
    }
    case 'COMPONENT_UNMEASURED':
    case 'COMPONENT_OUTDATED': {
      const note = row?.components.find((c) => c.features.includes(id));
      const label = note?.name ?? names.feature;
      if (code === 'COMPONENT_OUTDATED') return say('note', label, t('component.newer'));
      return say('note', label, note && note.unmeasured.length > 0 ? unmeasuredText(note.unmeasured) : t('warning.unmeasured.text'));
    }
    case 'LOFT_SWINGS':
      return say('warn', t('warning.loft.label'), t('warning.loft.text', names));
    case 'CUTS_NOTHING':
      return say('warn', t('warning.idle.label'), t('warning.idle.text', names));
    case 'TRAILING_EDGE_THIN':
      return say('warn', t('warning.tail.label'), t('warning.tail.text', names));
    case 'GEAR_UNDERCUT':
      return say('warn', t('warning.undercut.label'), t('warning.undercut.text', names));
    case 'GEAR_CONTACT_LOW':
      return say('warn', t('warning.contact.label'), t('warning.contact.text'));
    case 'ORIENTATION_LOST':
      return say('warn', t('warning.lies.label'), t('warning.lies.text', names));
    case 'REF_MOVED':
      return say('warn', t('warning.moved.label'), t(isCutFace(reference) ? 'warning.moved.cut' : 'warning.moved.text', names));
    case 'REF_CHECK_SKIPPED':
      return say('note', t('warning.skipped.label'), t('warning.skipped.text', names));
    case 'AS_MODELED':
      return say('note', t('warning.asModeled.label'), t('warning.asModeled.text', names));
    case 'ALIAS_REMOVED':
      return say('note', t('warning.alias.label'), t('warning.alias.text', names));
    case 'REFERENCE_LICENSE':
      return say('warn', t('warning.license.label'), t('warning.license.text', names));
    case 'DOES_NOT_FIT':
      return say('warn', t('warning.plate.label'), t('export.doesNotFit'));
    case 'MOVED_INTO_THE_WAY':
      return say('warn', t('warning.slicerMoves.label'), t('warning.slicerMoves.text', names));
    case 'LAYOUT_RULE': {
      // The core names the rule by its id, and the project has its sentence.
      const rule = layout?.rules.find((r) => r.id === reference)?.text;
      return say('warn', t('warning.layoutRule.label'), rule === undefined ? t('warning.layoutRule.any') : t('warning.layoutRule.text', { rule }));
    }
    // What came into a slot of the layout (F-413).
    case 'SLOT_SIZES':
      return say('note', t('warning.slotSizes.label'), t('warning.slotSizes.text', { slot: slotName(layout, reference) }));
    case 'SLOT_SIZES_WAIT':
      return say('warn', t('warning.slotSizesWait.label'), t('warning.slotSizesWait.text', { slot: slotName(layout, reference) }));
    case 'SLOT_SIZE_KEPT':
      return say('warn', t('warning.slotSizeKept.label'), t('warning.slotSizeKept.text', { parameter: reference }));
    case 'SLOT_SIZE_UNKNOWN':
      return say('warn', t('warning.slotSizeUnknown.label'), t('warning.slotSizeUnknown.text', { parameter: reference }));
    case 'SLOT_BROUGHT':
      return say('note', t('warning.slotBrought.label'), t('warning.slotBrought.text', { ...names, slot: slotName(layout, reference) }));
    case 'SLOT_TWICE':
      return say('warn', t('warning.slotTwice.label'), t('warning.slotTwice.text', { ...names, slot: slotName(layout, reference) }));
    case 'KEPT_BROKEN':
      return say('warn', t('warning.keptBroken.label'), t('warning.keptBroken.text', names));
    case 'VERSION_NOT_KEPT':
      return say('warn', t('warning.notKept.label'), t('failure.print_not_kept'));
    case 'JOINTS_OPEN':
      return say('warn', t('warning.jointsOpen.label'), t('warning.jointsOpen.text', { joint: readable(reference) }));
    case 'TEXT_NOT_MIRRORED':
      return say('note', t('warning.sameText.label'), t('warning.sameText.text', names));
    case 'COMPONENT_NOT_MIRRORED':
      return say('warn', t('warning.offItsHoles.label'), t('warning.offItsHoles.text', names));
    case 'JOINTS_NOT_MIRRORED':
      return say('note', t('warning.jointsAlone.label'), t('warning.jointsAlone.text', names));
    // The pieces of a split part, two of them by their joint (F-803).
    case 'JOINT_LEFT_OUT':
      return say('warn', t('warning.jointLeftOut.label'), t('warning.jointLeftOut.text', { ...names, other: partName(reference) }));
    case 'JOINT_PLACED_ANEW':
      return say('note', t('warning.jointAnew.label'), t('warning.jointAnew.text', { ...names, other: partName(reference) }));
    case 'JOINT_CHANGED':
      return say('warn', t('warning.jointChanged.label'), t('warning.jointChanged.text', { ...names, other: partName(reference) }));
    case 'FEATURE_LEFT_OUT':
      return say('warn', t('warning.featureLeftOut.label'), t('warning.featureLeftOut.text', names));
    case 'NUMBER_LEFT_OUT':
      return say('note', t('warning.numberLeftOut.label'), t('warning.numberLeftOut.text', names));
    case 'PIECE_TOO_BIG':
      return say('warn', t('warning.pieceTooBig.label'), t('warning.pieceTooBig.text', names));
    case 'VEHICLE_SIZE':
      return say('warn', t('warning.vehicle.label'), t('warning.vehicle.text', { parameter: reference }));
    case 'SCALED_SIZE':
      return say('note', t('warning.scaled.label'), t('warning.scaled.text', names));
    case 'SLICER_NOT_OPENED':
      return say('warn', t('warning.slicer.label'), t('slicer.notOpened'));
    case 'MEASURE_MISSING':
    case 'MEASURE_INVALID':
      return say('note', t('warning.measure.label'), t('warning.measure.text'));
    default:
      return say('warn', t('warning.other.label'), message ? plainMessage(message, part) : t('warning.other.text'));
  }
}

/** What a swapped component left, or what the app did about something the user had changed (F-405). */
function swapNote({ code, part = '', feature: id = '', reference = '', mm }: ToolWarning, say: (tone: Note['tone'], label: string, text: string) => Note): Note | null {
  const [feature, other] = [featureName(part, id), pathName(reference)];
  // Lengths show to 0.01 mm (NF-21).
  const length = mm === undefined ? '' : sizeNumber(Math.round(mm * 100) / 100);
  const names = { feature, hole: reference, other, space: reference, mm: length, part: partName(part), value: id === '' ? reference : feature };
  switch (code) {
    case 'SWAP_HOLE_OFF':
      return say('warn', t('warning.swap.holes.label'), t('warning.swap.holeOff.text', names));
    case 'SWAP_HOLE_NARROW':
      return say('warn', t('warning.swap.holes.label'), t('warning.swap.holeNarrow.text', names));
    case 'SWAP_HOLE_SHALLOW':
      return say('warn', t('warning.swap.holes.label'), t('warning.swap.holeShallow.text', names));
    case 'SWAP_ONE_SCREW':
      return say('warn', t('warning.swap.oneScrew.label'), t('warning.swap.oneScrew.text', names));
    case 'SWAP_NO_SCREW':
      return say('warn', t('warning.swap.noScrew.label'), t('warning.swap.noScrew.text', names));
    case 'SWAP_IN_THE_WAY': {
      const piece = `swap.piece.${reference}`;
      return say('warn', t('warning.swap.inTheWay.label'), t('warning.swap.inTheWay.text', { ...names, piece: t(isMessageKey(piece) ? piece : 'swap.piece.body') }));
    }
    case 'SWAP_TIGHT': {
      const piece = `swap.piece.${reference}`;
      return say('warn', t('warning.swap.tight.label'), t('warning.swap.tight.text', { ...names, piece: t(isMessageKey(piece) ? piece : 'swap.piece.body') }));
    }
    case 'SWAP_HITS':
      return mm === undefined
        ? say('warn', t('warning.swap.close.label'), t('warning.swap.close.text', names))
        : say('warn', t('warning.swap.hits.label'), t('warning.swap.hits.text', names));
    case 'SWAP_KEEPS_FREE':
      return say('warn', t('warning.swap.keepsFree.label'), t('warning.swap.keepsFree.text', names));
    case 'SWAP_NO_ROOM':
      return say('warn', t('warning.swap.noRoom.label'), t(mm === undefined ? 'warning.swap.noRoom.text' : 'warning.swap.tooLong.text', names));
    case 'SWAP_EDGE':
      return say('warn', t('warning.swap.edge.label'), t('warning.swap.edge.text', names));
    case 'SWAP_SCREW_LONG':
      return say('warn', t('warning.swap.screwLong.label'), t('warning.swap.screwLong.text', names));
    case 'SWAP_SHAFT_SHORT':
      return say('warn', t('warning.swap.shaft.label'), t('warning.swap.shaft.text', names));
    case 'SWAP_LENGTH':
      return say('warn', t('warning.swap.length.label'), t('warning.swap.length.text', names));
    case 'SWAP_MEASURE':
      return say('warn', t('warning.swap.measure.label'), t(mm === undefined ? 'warning.swap.measure.value' : 'warning.swap.measure.text', names));
    case 'SWAP_RESET':
      return say('note', t('warning.swap.reset.label'), t('warning.swap.reset.text', names));
    case 'SWAP_KEPT':
      return say('note', t('warning.swap.kept.label'), t('warning.swap.kept.text', names));
    case 'SWAP_NOT_REMADE':
      return say('warn', t('warning.swap.notRemade.label'), t('warning.swap.notRemade.text', names));
    case 'SWAP_UNCHECKED':
      return say('warn', t('warning.swap.unchecked.label'), t('warning.swap.unchecked.text', names));
    default:
      return null;
  }
}

/** The warnings of an edit, each said once: several features may share one. */
export function warningNotes(warnings: readonly ToolWarning[], shown: Shown): Note[] {
  const notes = warnings.map((warning) => warningNote(warning, shown));
  return notes.filter((note, i) => notes.findIndex((n) => n.label === note.label && n.text === note.text) === i);
}
