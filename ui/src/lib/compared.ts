// What differs between the project and the kept version that is held against
// it (F-114, F-205). The core compares them; this puts what it says of the
// change, of the checks and of the whole project in one list.
import { comparedChecks } from './analyze-results';
import type { PreviewView } from './core';
import type { CoreState } from './core-state.svelte';
import { t } from './i18n/index.svelte';
import { partName } from './names.svelte';
import { previewRows, type PreviewRow } from './preview';

/**
 * The checks of the altered parts that come out otherwise in the version. One
 * that passes there and never ran here, as in a project that is made for no
 * printer yet, is no news.
 */
function checkRows(core: CoreState, preview: PreviewView): PreviewRow[] {
  return preview.parts.flatMap(({ part, change }) => {
    if (change !== 'changed') return [];
    const now = core.checks.find((checks) => checks.part === part);
    // A part whose shape and target are the same has the checks it has now.
    const then = preview.checks.find((checks) => checks.part === part) ?? now;
    return comparedChecks(now, then)
      .filter(({ differs, statuses }) => differs && !(statuses?.includes(null) && statuses.includes('pass')))
      .map(({ label, values: [before, after], statuses }) => ({
        label: `${partName(part)} · ${label}`,
        before,
        after,
        note: null,
        ...(statuses?.[1] === 'warn' || statuses?.[1] === 'fail' ? { warning: true } : {}),
      }));
  });
}

/** What differs between the project now and the version that is compared: what the preview lists, the checks, and what of the whole project is another. */
export function comparedRows(core: CoreState): PreviewRow[] {
  const { pendingChange: preview, versions } = core;
  if (preview === null || versions.comparing === null) return [];
  const other = (label: string): PreviewRow => ({ label, before: null, after: null, note: t('versions.differs') });
  return [
    ...previewRows(preview, t, core.slicing.parts),
    ...checkRows(core, preview),
    ...(preview.blueprints === null ? [] : [other(t('versions.also.blueprints'))]),
    ...versions.comparing.also.map((also) => other(t(`versions.also.${also}`))),
  ];
}

/** The parts of the compared version that do not rebuild, by name. */
export function brokenParts(core: CoreState): string[] {
  if (core.versions.comparing === null) return [];
  return (core.pendingChange?.meshes ?? []).filter((mesh) => mesh.error !== null).map((mesh) => partName(mesh.part));
}
