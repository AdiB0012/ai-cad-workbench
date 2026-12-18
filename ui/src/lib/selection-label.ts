// How the window names a selected thing: in the viewport's selection list
// and on the messages that carried it (F-110).
import type { Selected } from './core';
import { t } from './i18n/index.svelte';

/** A selected thing as the window names it. */
export function selectionLabel(selected: Selected): string {
  const reference = selected.reference;
  if (!reference) return t('selection.part', { part: selected.part });
  if ('face' in reference) {
    return t(reference.expect ? 'selection.faceAll' : 'selection.face', { part: selected.part, name: reference.face });
  }
  return t('selection.edge', { part: selected.part, a: reference.edge[0], b: reference.edge[1] });
}
