// The "made for" line of a part or a project (F-800): the core sends the
// target's pieces, and this words them in the user's language (NF-19).
// The names come from the project's file and show as text (F-810).
import type { MadeFor, NozzleMaterial } from './core';
import { locale, type MessageKey } from './i18n/index.svelte';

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

/** Such as "0.4 mm nozzle" or "0.4 mm brass nozzle". */
export function nozzleLine(mm: number, material: NozzleMaterial, t: Translate): string {
  return t(NOZZLES[material], { mm: new Intl.NumberFormat(locale()).format(mm) });
}

/** Such as "Bambu Lab P1S · 0.4 mm nozzle · PETG · Bambu Textured PEI Plate". */
export function madeForLine(made: MadeFor, t: Translate): string {
  const target = made.target;
  if (!target) return t('target.unreadable', { name: made.name });
  const nozzle = nozzleLine(target.nozzle_mm, target.nozzle_material, t);
  return [target.printer.name, nozzle, target.material.name, target.plate.name].join(' · ');
}
