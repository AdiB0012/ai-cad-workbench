// The "made for" line of a part or a project, and what its picker sets
// (F-800): the core sends the target's pieces and the choices, and this
// words them in the user's language (NF-19). The names come from the
// project's file and show as text (F-810).
import type { MadeFor, NozzleChoice, NozzleMaterial, PrinterChoice, TargetChoices, TargetView } from './core';
import { locale, type MessageKey } from './i18n/index.svelte';

type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

/** Such as "Bambu Lab P1S · 0.4 mm nozzle · PETG · Bambu Textured PEI Plate". */
export function madeForLine(made: MadeFor, t: Translate): string {
  return made.target ? targetLine(made.target, t) : t('target.unreadable', { name: made.name });
}

export function targetLine(target: TargetView, t: Translate): string {
  const nozzle = nozzleLabel(target.nozzle_mm, target.nozzle_material, t);
  return [target.printer.name, nozzle, target.material.name, target.plate.name].join(' · ');
}

/** Such as "0.4 mm nozzle"; a hardened steel one says so. */
export function nozzleLabel(mm: number, material: NozzleMaterial, t: Translate): string {
  return t(material === 'hardened_steel' ? 'target.nozzleHardened' : 'target.nozzle', {
    mm: new Intl.NumberFormat(locale()).format(mm),
  });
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

/** The choices of `made`: where the picker starts. */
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
