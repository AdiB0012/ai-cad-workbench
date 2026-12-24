// The "made for" line of a part or a project, and what its picker sets
// (F-800): the core sends the target's pieces and the choices, and this
// words them in the user's language (NF-19). The names come from the
// project's file and show as text (F-810).
import type { MadeFor, NozzleChoice, NozzleMaterial, PrinterChoice, TargetChoices, TargetView } from './core';
import { locale, type MessageKey } from './i18n/index.svelte';
import { partName } from './names.svelte';

type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

// Stainless steel is the usual nozzle, and one the slicer did not name is
// not guessed (F-500): both go by their diameter alone.
const NOZZLES: Record<NozzleMaterial, MessageKey> = {
  stainless_steel: 'target.nozzle',
  hardened_steel: 'target.nozzleHardened',
  brass: 'target.nozzleBrass',
  tungsten_carbide: 'target.nozzleCarbide',
  unknown: 'target.nozzle',
};

/** Such as "Bambu Lab P1S · 0.4 mm nozzle · PETG · Bambu Textured PEI Plate". */
export function madeForLine(made: MadeFor, t: Translate): string {
  return made.target ? targetLine(made.target, t) : t('target.unreadable', { name: made.name });
}

export function targetLine(target: TargetView, t: Translate): string {
  const nozzle = nozzleLabel(target.nozzle_mm, target.nozzle_material, t);
  return [target.printer.name, nozzle, target.material.name, target.plate.name].join(' · ');
}

/** Such as "0.4 mm nozzle", with its material where that is not the usual one. */
export function nozzleLabel(mm: number, material: NozzleMaterial, t: Translate): string {
  return t(NOZZLES[material], { mm: new Intl.NumberFormat(locale()).format(mm) });
}

/** What the picker has chosen, by id; '' where nothing is chosen yet. */
export interface TargetPick {
  printer: string;
  /** As {@link nozzleKey} writes it. */
  nozzle: string;
  plate: string;
  material: string;
}

/** A nozzle's diameter and material as one value, for a list. */
export function nozzleKey(nozzle: Pick<NozzleChoice, 'diameter_mm' | 'material'>): string {
  return `${nozzle.diameter_mm} ${nozzle.material}`;
}

/** The line with whose target it is, such as "Made for Bambu Lab P1S · …", for a place that does not say so. */
export function whoseLine(part: string | null, made: MadeFor | null, t: Translate): string {
  if (!made) return part === null ? t('target.none') : t('target.noneOf', { part: partName(part) });
  const whose = part === null ? t('target.madeFor') : t('target.madeForOf', { part: partName(part) });
  return `${whose} ${madeForLine(made, t)}`;
}

/** The choices of a target that can be used, and '' for each without one. */
export function pickOf(made: MadeFor | null): TargetPick {
  const target = made?.target;
  if (!target) return { printer: '', nozzle: '', plate: '', material: '' };
  return {
    printer: target.printer.id,
    nozzle: nozzleKey({ diameter_mm: target.nozzle_mm, material: target.nozzle_material }),
    plate: target.plate.id,
    material: target.material.id,
  };
}

/**
 * `pick` moved to another printer: the nozzle and the plate stay where the
 * printer takes them, and are the ones that ship with it otherwise.
 */
export function withPrinter(pick: TargetPick, printer: PrinterChoice): TargetPick {
  const nozzle =
    printer.nozzles.find((n) => nozzleKey(n) === pick.nozzle) ?? printer.nozzles.find((n) => n.included);
  const plate = printer.plates.find((p) => p.id === pick.plate) ?? printer.plates.find((p) => p.included);
  return { ...pick, printer: printer.id, nozzle: nozzle ? nozzleKey(nozzle) : '', plate: plate?.id ?? '' };
}

/**
 * Where the picker starts: at the target, or, for one that cannot be used,
 * at the choices its entry still names. A nozzle or a plate that the printer
 * does not take gives way to the one that ships with it, as the picker shows.
 */
export function startOf(made: MadeFor | null, choices: TargetChoices): TargetPick {
  const kept = made?.kept;
  if (!kept) return pickOf(made);
  const printer = choices.printers.find((p) => p.id === kept.printer);
  const material = choices.materials.some((m) => m.id === kept.material) ? kept.material : '';
  const pick = { printer: '', nozzle: nozzleKey(kept.nozzle), plate: kept.plate, material };
  return printer ? withPrinter(pick, printer) : { ...pick, nozzle: '', plate: '' };
}

/** The fields of `set_target` for a whole pick, and the target's names, or `null` while a choice is missing. */
export function chosen(
  pick: TargetPick,
  choices: TargetChoices,
): { input: Record<string, string | number>; target: TargetView } | null {
  const printer = choices.printers.find((p) => p.id === pick.printer);
  const nozzle = printer?.nozzles.find((n) => nozzleKey(n) === pick.nozzle);
  const plate = printer?.plates.find((p) => p.id === pick.plate);
  const material = choices.materials.find((m) => m.id === pick.material);
  if (!printer || !nozzle || !plate || !material) return null;
  return {
    input: {
      printer: printer.id,
      nozzle_mm: nozzle.diameter_mm,
      nozzle_material: nozzle.material,
      plate: plate.id,
      material: material.id,
    },
    target: {
      printer: { id: printer.id, name: printer.name },
      nozzle_mm: nozzle.diameter_mm,
      nozzle_material: nozzle.material,
      plate: { id: plate.id, name: plate.name },
      material,
      // The core says so once the target is set (F-501).
      calibrated: false,
    },
  };
}
