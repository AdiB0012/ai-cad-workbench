// Guided recovery in words (F-214, UC-11): what failed and where, what each
// fix does, and the history step an accepted fix makes. The core sends all
// of it as data; this only words it in the UI's language (NF-19).
import type { Fix, FixSize, FixesView, ToolError } from './core';
import { locale, type MessageKey } from './i18n/index.svelte';
import { featureName, partName } from './names.svelte';

type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

/** "a", "a and b" or "a, b and c", as the language joins them. */
function listed(items: string[]): string {
  return new Intl.ListFormat(locale(), { type: 'conjunction' }).format(items);
}

/** The input fields that hold a face or an edge, such as `on.face` and `edges[0].edge[1]`. */
const REFERENCE_FIELD = /(^|\.)face$|(^|\.)edge(\[|$)/;

/** What failed and where, in one plain sentence. */
export function failureText(error: Pick<ToolError, 'code' | 'part' | 'feature' | 'field'>, t: Translate): string {
  const part = partName(error.part ?? '');
  if (!error.feature) {
    if (error.code === 'WORKER_CRASHED') return t('fix.failed.crashed', { part });
    if (error.code === 'LIMIT_EXCEEDED') return t('fix.failed.slow', { part });
    return t('fix.failed.part', { part });
  }
  const where = { part, feature: featureName(error.part ?? '', error.feature) };
  if (error.code === 'KERNEL_FAILED') return t('fix.failed.kernel', where);
  if (error.code === 'REF_AMBIGUOUS') return t('fix.failed.ambiguous', where);
  if (error.code === 'REF_NOT_FOUND' || REFERENCE_FIELD.test(error.field ?? '')) return t('fix.failed.reference', where);
  // Appendix B, section 6, rule 6: a feature without its intent record is not built.
  if (error.field === 'intent') return t('fix.failed.intent', where);
  return t('fix.failed.values', where);
}

function sizeText(part: string, size: FixSize, t: Translate): string {
  const names: Record<string, MessageKey> = {
    radius: 'fix.size.radius',
    thickness: 'fix.size.thickness',
    height: 'fix.size.height',
    depth: 'fix.size.depth',
  };
  const name = size.parameter ?? t(names[size.field] ?? 'fix.size.distance', { feature: featureName(size.part ?? part, size.feature ?? '') });
  const mm = new Intl.NumberFormat(locale(), { maximumFractionDigits: 3, useGrouping: false });
  const values = { name, value: mm.format(size.value_mm), was: mm.format(size.was_mm) };
  // F-102: a number that takes an expression's place says so.
  return size.expression ? t('fix.sizeOf', { ...values, expression: size.expression }) : t('fix.size', values);
}

/** What a fix of `part` does. */
export function fixText(part: string, fix: Fix, t: Translate): string {
  const name = (feature: string) => featureName(part, feature);
  switch (fix.kind) {
    case 'smaller':
      return t('fix.smaller', { sizes: listed(fix.sizes.map((size) => sizeText(part, size, t))) });
    case 'repick':
      return t('fix.repick', { features: listed(fix.features.map(name)), face: fix.face, reference: fix.reference });
    case 'all_pieces':
      return t('fix.allPieces', { feature: name(fix.feature), reference: fix.reference });
    case 'order':
      return t(fix.place === 'before' ? 'fix.before' : 'fix.after', { feature: name(fix.feature), other: name(fix.other) });
    case 'remove':
      return t('fix.remove', { features: listed(fix.features.map((f) => featureName(f.part, f.feature))) });
  }
}

/** What becomes of the refused change, or `null` when there was none. */
export function fateText(fix: Fix, t: Translate): string | null {
  if (!fix.change) return null;
  return t(`fix.change.${fix.change}`);
}

/** The history step an accepted fix makes: the change with what fixed it, or the fix alone where it corrects or replaces the change. */
export function stepText(view: Pick<FixesView, 'change' | 'error'>, fix: Fix, t: Translate): string {
  const text = fixText(view.error.part ?? '', fix, t);
  return view.change !== null && fix.change === 'kept' ? t('fix.step', { change: view.change, fix: text }) : text;
}
