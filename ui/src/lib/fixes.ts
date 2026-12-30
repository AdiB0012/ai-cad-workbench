// Fixes in words, for guided recovery (F-214, UC-11), for what a print check
// finds (F-505) and for a print that went wrong (F-907): what failed and where, what each fix does, and the
// history step an accepted fix makes. The core sends all of it as data; this
// only words it in the UI's language (NF-19).
import { resultLabel } from './checks';
import type { CheckResult, Fix, FixAction, FixSize, FixesView, ToolError } from './core';
import { locale, type MessageKey } from './i18n/index.svelte';
import { featureName, partName } from './names.svelte';

type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

/** How much of the view the card with the fixes covers at the right, with its margin, in CSS pixels. */
export const FIX_CARD_PX = 352;

/** "a", "a and b" or "a, b and c", as the language joins them. */
export function listed(items: string[]): string {
  return new Intl.ListFormat(locale(), { type: 'conjunction' }).format(items);
}

/** The input fields that hold a face or an edge, such as `on.face` and `edges[0].edge[1]`. */
const REFERENCE_FIELD = /(^|\.)face$|(^|\.)edge(\[|$)/;

/**
 * The faces at an edge along which alone two sides of a part meet, when that
 * is the failure (F-101); empty for any other. It is the one failure of the
 * kernel's kind that names an edge.
 */
export function touchingFaces(error: Pick<ToolError, 'code' | 'reference'>): string[] {
  if (error.code !== 'KERNEL_FAILED') return [];
  const pair = /^edge\((.+), (.+)\)$/.exec(error.reference ?? '');
  return pair ? [...new Set(pair.slice(1))] : [];
}

/** Whether both `faces` are sides of `feature` itself: two shapes of its own sketch that touch. */
function ownShapes(faces: string[], feature: string): boolean {
  return faces.length === 2 && faces.every((face) => face.startsWith(`${feature}.side[`));
}

/** What failed and where, in one plain sentence. */
export function failureText(error: Pick<ToolError, 'code' | 'part' | 'feature' | 'field' | 'reference'>, t: Translate): string {
  const part = partName(error.part ?? '');
  if (!error.feature) {
    if (error.code === 'WORKER_CRASHED') return t('fix.failed.crashed', { part });
    if (error.code === 'LIMIT_EXCEEDED') return t('fix.failed.slow', { part });
    return t('fix.failed.part', { part });
  }
  const where = { part, feature: featureName(error.part ?? '', error.feature) };
  const touching = touchingFaces(error);
  if (touching.length > 0) {
    const failed = ownShapes(touching, error.feature) ? 'fix.failed.shapesTouch' : 'fix.failed.touches';
    return t(failed, { ...where, faces: listed(touching) });
  }
  if (error.code === 'KERNEL_FAILED') return t('fix.failed.kernel', where);
  if (error.code === 'REF_AMBIGUOUS') return t('fix.failed.ambiguous', where);
  if (error.code === 'REF_NOT_FOUND' || REFERENCE_FIELD.test(error.field ?? '')) return t('fix.failed.reference', where);
  // Appendix B, section 6, rule 6: a feature without its intent record is not built.
  if (error.field === 'intent') return t('fix.failed.intent', where);
  return t('fix.failed.values', where);
}

/** A length or another number, to three decimals at most, in the UI's language. */
export function numberText(value: number): string {
  return new Intl.NumberFormat(locale(), { maximumFractionDigits: 3, useGrouping: false }).format(value);
}

/** A parameter's value as text, in its own unit. */
function valueText(value: number, unit: 'mm' | 'deg' | undefined): string {
  if (unit === 'deg') return `${numberText(value)}°`;
  return unit ? `${numberText(value)} ${unit}` : numberText(value);
}

function sizeText(part: string, size: FixSize, t: Translate): string {
  const names: Record<string, MessageKey> = {
    radius: 'fix.size.radius',
    thickness: 'fix.size.thickness',
    width: 'fix.size.width',
    length: 'fix.size.length',
    d: 'fix.size.diameter',
    across_flats: 'fix.size.acrossFlats',
    corner_radius: 'fix.size.cornerRadius',
    height: 'fix.size.height',
    depth: 'fix.size.depth',
  };
  const name = size.parameter ?? t(names[size.field] ?? 'fix.size.distance', { feature: featureName(size.part ?? part, size.feature ?? '') });
  const values = { name, value: numberText(size.value_mm), was: numberText(size.was_mm) };
  // F-102: a number that takes an expression's place says so.
  return size.expression ? t('fix.sizeOf', { ...values, expression: size.expression }) : t('fix.size', values);
}

/** The part the fixes are for. */
export function fixedPart(view: Pick<FixesView, 'error' | 'finding' | 'print'>): string {
  return view.error?.part ?? view.finding?.part ?? view.print?.part ?? '';
}

/** What a fix of `part` does. */
export function fixText(part: string, fix: FixAction, t: Translate): string {
  const name = (feature: string) => featureName(part, feature);
  const sizes = (all: FixSize[]) => listed(all.map((size) => sizeText(part, size, t)));
  switch (fix.kind) {
    case 'smaller':
    case 'thicker':
      return t('fix.smaller', { sizes: sizes(fix.sizes) });
    case 'nearer':
      return t('fix.nearer', { name: fix.parameter, value: valueText(fix.value, fix.unit), was: valueText(fix.was, fix.unit) });
    case 'join':
      return t('fix.join', { sizes: sizes(fix.sizes) });
    case 'grow':
      return t('fix.grow', { face: fix.face, mm: numberText(fix.by_mm) });
    case 'straighten':
      return t('fix.straighten', { feature: name(fix.feature) });
    case 'repick':
      return t('fix.repick', { features: listed(fix.features.map(name)), face: fix.face, reference: fix.reference });
    case 'all_pieces':
      return t('fix.allPieces', { feature: name(fix.feature), reference: fix.reference });
    case 'order':
      return t(fix.place === 'before' ? 'fix.before' : 'fix.after', { feature: name(fix.feature), other: name(fix.other) });
    case 'remove':
      return t('fix.remove', { features: listed(fix.features.map((f) => featureName(f.part, f.feature))) });
    case 'roof':
      return t(fix.shape === 'flat' ? 'fix.roofFlat' : 'fix.roofTeardrop', { holes: listed(fix.holes.map(name)) });
    case 'chamfer':
      return t('fix.chamfer', { fillets: listed(fix.fillets.map(name)) });
    case 'bridge': {
      const holes = listed((fix.holes ?? []).map(name));
      const seats = listed((fix.seats ?? []).map(name));
      if (!seats) return t('fix.bridge', { holes });
      return holes ? t('fix.bridgeAndSteps', { holes, seats }) : t('fix.steps', { seats });
    }
    case 'turn':
      return fix.face ? t('fix.turnFace', { face: fix.face }) : t('fix.turnUp', { up: fix.up ?? '' });
    case 'round': {
      const words = { count: fix.corners, mm: numberText(fix.mm) };
      if (fix.bevel) return t(fix.corners === 1 ? 'fix.bevelOne' : 'fix.bevel', words);
      return t(fix.corners === 1 ? 'fix.roundOne' : 'fix.round', words);
    }
    case 'foot':
      return t('fix.foot', { mm: numberText(fix.mm) });
    case 'material':
      return t('fix.material', { name: fix.name, was: fix.was });
    case 'together':
      // Two walls of one sketch get thicker by the same words.
      return [...new Set(fix.actions.map((action) => fixText(part, action, t)))].join('. ');
  }
}

/** Whether the core looks for fixes of `result` (F-505): a pass needs none, and a note, such as a sharp corner, is the design's own choice. */
export function fixable(result: CheckResult): boolean {
  return result.status === 'warn' || result.status === 'fail';
}

/** What becomes of the refused change, or what the print check says after the fix; `null` without either. */
export function fateText(fix: Fix, t: Translate): string | null {
  if (fix.result) return fixable(fix.result) ? t('fix.left', { finding: resultLabel(fix.result) }) : t('fix.passes');
  if (!fix.change) return null;
  return t(`fix.change.${fix.change}`);
}

/** The history step an accepted fix makes: the change with what fixed it, or the fix alone where it corrects or replaces the change. */
export function stepText(view: Pick<FixesView, 'change' | 'error' | 'finding' | 'print'>, fix: Fix, t: Translate): string {
  const text = fixText(fixedPart(view), fix, t);
  return view.change !== null && fix.change === 'kept' ? t('fix.step', { change: view.change, fix: text }) : text;
}
