// The actions that put one bought component in the place of another (F-405),
// one for each component that stands in the project, so the palette, the
// right-click menu and the panels have the same (NF-20).
import type { Actions } from './actions';
import type { CoreState } from './core-state.svelte';
import type { MessageKey } from './i18n/index.svelte';
import { lockedBy, openSwap } from './menu/design-bar';
import type { EditMenu } from './menu/edit-menu.svelte';
import { fullName } from './names.svelte';
import { selectedComponent, swappable, type Placed } from './swap';
import type { View } from './view.svelte';

/** The id of the action that opens the form for the component at `at`. */
export const swapAction = ({ part, feature }: Placed): string => `swap.open.${part}.${feature}`;

export function registerSwapActions(actions: Actions, core: CoreState, view: View, menu: EditMenu): () => void {
  const why = (): MessageKey | null => lockedBy(core) ?? (menu.sending ? 'design.sending' : null);
  const removes = core.parts.flatMap((held) =>
    swappable(held).map(({ id }) => {
      const at = { part: held.id, feature: id };
      return actions.register({
        id: swapAction(at),
        label: () => 'swap.open',
        title: () => 'swap.openTitle',
        params: () => ({ component: fullName(held.id, id) }),
        enabled: () => core.recovery === null && why() === null,
        why,
        run: () => openSwap({ actions, view, menu }, at, held.bought),
      });
    }),
  );
  return () => removes.forEach((remove) => remove());
}

/** What the right-click menu offers for the one component that is selected, or for the picked feature, by the id of its action. */
export function swapEntries(actions: Actions, core: CoreState, about: 'selection' | 'feature'): string[] {
  const [only, more] = core.selectedRefs;
  const picked = core.selection;
  const at = about === 'feature' ? picked && { part: picked.part, feature: picked.feature.id } : only && !more ? selectedComponent(core, only) : null;
  return at && actions.has(swapAction(at)) ? [swapAction(at)] : [];
}
