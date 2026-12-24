// How the window names a selected thing: in the viewport's selection list
// and on the messages that carried it (F-110).
import type { Selected } from './core';
import { t } from './i18n/index.svelte';
import { featureName, placeName } from './names.svelte';

/** A selected thing as the window names it, with the place its part stands at where that matters (F-119). */
export function selectionLabel(selected: Selected, place: string | null = null): string {
  const reference = selected.reference;
  const part = placeName(place ?? selected.part, selected.part);
  if (!reference) return t('selection.part', { part });
  if ('feature' in reference) return t('selection.feature', { part, feature: featureName(selected.part, reference.feature) });
  if ('face' in reference) {
    return t(reference.expect ? 'selection.faceAll' : 'selection.face', { part, name: reference.face });
  }
  return t('selection.edge', { part, a: reference.edge[0], b: reference.edge[1] });
}
