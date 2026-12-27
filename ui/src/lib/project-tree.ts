// What the project tree shows of the model (spec section 7, "Layout"): one
// part is open, with its details, features and prints, and every other one
// is a line. Which one is open belongs to the window (AD-01).
import type { Actions } from './actions';
import type { Bought, PartView, TreeSection } from './core';
import { TREE_SECTIONS } from './core/types';
import type { CoreState } from './core-state.svelte';
import { boughtKey, boughtName, boughtWhere } from './gist';
import { t, type MessageKey } from './i18n/index.svelte';
import { ABOVE_THE_TREE, type View } from './view.svelte';

/** The part that is open in the project tree: the one last in view, else the first. */
export function openedPart(core: CoreState, view: View): PartView | null {
  return core.parts.find((part) => part.id === view.lastPart) ?? core.parts[0] ?? null;
}

/**
 * Opens `part` in the project tree. What is selected on another part is let
 * go: it would keep the window's panels on that part.
 */
export function openPart(core: CoreState, view: View, part: string): void {
  view.lastPart = part;
  if (core.selectedRefs.some((selected) => selected.part !== part)) void core.clearSelection();
}

/**
 * Selects what places a kind of bought part, and shows the parts that hold
 * it. The part that is open stays open when it holds some, else the first
 * that does opens: the one selected last is the one in view. The one feature
 * that places it there is picked, too.
 */
export async function selectBought(core: CoreState, view: View, { at }: Pick<Bought, 'at'>): Promise<void> {
  const open = openedPart(core, view)?.id;
  const part = at.some((holder) => holder.part === open) ? open : at[0]?.part;
  const own = at.filter((holder) => holder.part === part);
  const features = [...at.filter((holder) => holder.part !== part), ...own].map(({ part, feature }) => ({ part, feature }));
  view.setHidden(
    features.map((feature) => feature.part),
    false,
  );
  // The core leaves out a part that shows none of them, such as one that does not rebuild.
  const shown = (await core.selectTarget({ features }, false)) && core.selectedRefs.some((selected) => selected.part === part);
  if (shown && own.length === 1) core.select(own[0]!.part, own[0]!.feature);
}

/** How a change that waits for Accept or Reject alters the features of `part`, by feature. */
export function changedFeatures(core: CoreState, part: string): Map<string, 'added' | 'removed' | 'changed'> {
  const change = core.pendingChange?.parts.find((p) => p.part === part);
  return new Map(change?.features.map((feature) => [feature.id, feature.change]));
}

/** The section's title. */
const TITLES: Record<TreeSection, MessageKey> = {
  layout: 'layouts.title',
  parts: 'project.parts',
  components: 'tree.components',
  features: 'tree.features',
  prints: 'prints.title',
  parameters: 'project.parameters',
  imports: 'imports.title',
  decisions: 'decisions.title',
};

export function sectionTitle(section: TreeSection): string {
  return t(TITLES[section]);
}

/**
 * Registers the button that folds each section of the project tree. The
 * palette has them too (NF-20): there, a section that is out of sight
 * comes into view.
 */
export function registerTreeActions(actions: Actions, core: CoreState, view: View): void {
  const inSight = (section: TreeSection) =>
    view.shows('project') === 'open' && (!view.treeFolded || (view.mode === 'assemble' && ABOVE_THE_TREE.includes(section)));
  for (const section of TREE_SECTIONS) {
    actions.register({
      id: `tree.section.${section}`,
      label: () => 'tree.fold',
      params: () => ({ section: sectionTitle(section) }),
      // Print prep has the prints beside the assistant. A project without
      // imported files has no list of them, and one that started empty no
      // layout, which shows where the parts are made and put together.
      enabled: () =>
        core.project !== null &&
        (section !== 'prints' || view.mode !== 'print') &&
        (section !== 'imports' || core.imports.files.length > 0) &&
        (section !== 'layout' || (core.layout !== null && (view.mode === 'design' || view.mode === 'assemble'))),
      run: () => (view.closed.has(section) || !inSight(section) ? view.showTree(section) : view.fold(section, true)),
    });
  }
}

/** Registers what selects each kind of bought part, and returns what takes it out again. The palette lists them (NF-20). */
export function registerBoughtActions(actions: Actions, core: CoreState, view: View): () => void {
  const removes = core.bought.map((bought) =>
    actions.register({
      id: `bought.${boughtKey(bought.item)}`,
      label: () => 'bought.select',
      title: () => 'bought.selectTitle',
      params: () => ({ name: boughtName(bought.item), where: boughtWhere(bought) }),
      pressed: () =>
        core.selectedRefs.length > 0 &&
        core.selectedRefs.every(({ part, reference }) =>
          bought.at.some((holder) => holder.part === part && reference !== null && 'feature' in reference && reference.feature === holder.feature),
        ),
      run: () => void selectBought(core, view, bought),
    }),
  );
  return () => removes.forEach((remove) => remove());
}
