// The "made for" line of a part or a project (F-800): the core sends the
// target's pieces, and this words them in the user's language (NF-19).
// The names come from the project's file and show as text (F-810).
import type { MadeFor } from './core';
import { locale, type MessageKey } from './i18n/index.svelte';

type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

/** Such as "Bambu Lab P1S · 0.4 mm nozzle · PETG · Bambu Textured PEI Plate". */
export function madeForLine(made: MadeFor, t: Translate): string {
  const target = made.target;
  if (!target) return t('target.unreadable', { name: made.name });
  const nozzle = t(target.nozzle_material === 'hardened_steel' ? 'target.nozzleHardened' : 'target.nozzle', {
    mm: new Intl.NumberFormat(locale()).format(target.nozzle_mm),
  });
  return [target.printer.name, nozzle, target.material.name, target.plate.name].join(' · ');
}
