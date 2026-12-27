// Which filament suits a part (F-502; docs/architecture.md, "UI
// architecture", the target picker): what the user can say about the part,
// the question the core gets, and its answer in the user's language. The
// core ranks the filaments (`suggest_material`); nothing here does.
import { numberIn } from './component-form';
import type { FilamentNeed, NeedReason, SuitedMaterial, TargetChoices, UnprintableMaterial } from './core';
import { locale, t, type MessageKey } from './i18n/index.svelte';
import { nozzleKey, type TargetPick } from './target';

/** What a part may have to stand, as the picker lists it. */
export const NEEDS = ['heat', 'knocks', 'load', 'stiff', 'flexible', 'rubbing', 'sun', 'lightweight'] as const satisfies readonly FilamentNeed[];

/** What the user said the part has to stand. */
export interface Stands {
  needs: readonly FilamentNeed[];
  /** How hot it gets, as typed; it counts while heat is one of the needs. */
  heat: string;
}

/** `needs` with `need` on or off. A part is stiff or flexible, so one takes the other's place. */
export function withNeed(needs: readonly FilamentNeed[], need: FilamentNeed, on: boolean): FilamentNeed[] {
  const other = need === 'stiff' ? 'flexible' : need === 'flexible' ? 'stiff' : null;
  return NEEDS.filter((n) => (n === need ? on : needs.includes(n) && !(on && n === other)));
}

/** Whether the typed heat is something else than a number. */
export function heatWrong(heat: string): boolean {
  return heat.trim() !== '' && numberIn(heat) === null;
}

/**
 * The question for `suggest_material`, or `null` while nothing is said. It
 * goes by the printer and the nozzle picked now, which may not be set yet.
 */
export function question(stands: Stands, part: string | null, pick: TargetPick, choices: TargetChoices): Record<string, unknown> | null {
  if (stands.needs.length === 0) return null;
  const heat = stands.needs.includes('heat') ? numberIn(stands.heat) : null;
  const printer = choices.printers.find((p) => p.id === pick.printer);
  const nozzle = printer?.nozzles.find((n) => nozzleKey(n) === pick.nozzle);
  return {
    needs: [...stands.needs],
    ...(heat === null ? {} : { temperature_c: heat }),
    ...(part === null ? {} : { part }),
    ...(printer ? { printer: printer.id } : {}),
    ...(nozzle ? { nozzle_mm: nozzle.diameter_mm, nozzle_material: nozzle.material } : {}),
  };
}

const number = (value: number) => new Intl.NumberFormat(locale(), { maximumFractionDigits: 2 }).format(value);

/** The value a reason rests on; rubbing and sun have none. */
const valueOf = (r: NeedReason) => r.softens_at_c ?? r.impact_kj_per_m2 ?? r.strength_mpa ?? r.stiffness_mpa ?? r.density_g_per_cm3;

/** Such as "Softens at 57 °C, too soon". */
export function reasonLine(reason: NeedReason): string {
  const value = valueOf(reason);
  const line = t(`filament.${reason.need}.${reason.grade}` as MessageKey, value === undefined ? {} : { value: number(value) });
  return reason.wet_mpa === undefined ? line : t('filament.wet', { line, value: number(reason.wet_mpa) });
}

/** What to see to before it prints well, as one line; '' for nothing. */
export function careLine(suited: SuitedMaterial): string {
  return (suited.care ?? []).map((care) => t(`filament.care.${care}`)).join(' ');
}

/** Such as "PA-CF needs a nozzle of hardened steel". */
export function leftOutLine(out: UnprintableMaterial): string {
  const why = out.why.map((why) => t(`filament.needs.${why}`, { mm: number(out.least_nozzle_mm ?? 0) }));
  return t('filament.leftOut', { name: out.name, why: new Intl.ListFormat(locale()).format(why) });
}
