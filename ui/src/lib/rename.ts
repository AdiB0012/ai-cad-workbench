// Renaming a part or a feature (D-03, F-107): F2, the right-click menu, the
// palette and a double-click in the project tree all open the same field in
// its row there (RenameField). The id stays, so nothing that refers to it
// changes.
import type { Actions } from './actions';
import type { CoreState } from './core-state.svelte';
import { lockedBy } from './menu/design-bar';
import { featureName, partName } from './names.svelte';
import { openPart } from './project-tree';
import type { Named, View } from './view.svelte';

/**
 * What F2 renames: what the user picked last. That is the feature picked in
 * the project tree, or the one part of the selection in the view.
 */
export function renameTarget(core: CoreState): Named | null {
  const parts = [...new Set(core.selectedRefs.map((s) => s.part))];
  const picked = core.selection;
  if (picked && (core.latest === 'feature' || parts.length === 0)) return { part: picked.part, feature: picked.feature.id };
  return parts.length === 1 && core.parts.some((part) => part.id === parts[0]) ? { part: parts[0]!, feature: null } : null;
}

/** What `target` is called. */
export function nameOf({ part, feature }: Named): string {
  return feature === null ? partName(part) : featureName(part, feature);
}

/** Whether a name can be given now: not while the assistant works or a change waits. */
export function canRename(core: CoreState): boolean {
  return core.recovery === null && lockedBy(core) === null && core.tools.some((tool) => tool.name === 'set_name');
}

/** Opens the field for another name of `target`, in the project tree. */
export function openRename(core: CoreState, view: View, target: Named): void {
  if (!canRename(core)) return;
  if (target.feature === null) {
    view.showTree('parts');
  } else {
    // A feature has its row while its part is open.
    openPart(core, view, target.part);
    view.showTree('features');
  }
  view.renaming = target;
}

/** Registers the action behind F2, the menu's entry and the palette's. */
export function registerRename(actions: Actions, core: CoreState, view: View): void {
  const target = () => renameTarget(core);
  actions.register({
    id: 'rename',
    label: () => 'rename',
    title: () => (target() ? 'rename.title' : 'rename'),
    shortcut: 'F2',
    params: () => ({ name: target() ? nameOf(target()!) : '' }),
    enabled: () => target() !== null && canRename(core),
    why: () => lockedBy(core),
    run: () => {
      const named = target();
      if (named) openRename(core, view, named);
    },
  });
}
