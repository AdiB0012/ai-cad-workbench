// The parts the user buys although they drew them in the project, such as a
// steel rod between two ball joints (F-404): who can be one, and the action
// that says so or takes it back. It is one of the right-click menu, of a
// part's row in Checks and of the palette (NF-20).
import type { Actions } from './actions';
import type { PartView } from './core';
import type { CoreState } from './core-state.svelte';
import { t, type MessageKey } from './i18n/index.svelte';
import { lockedBy } from './menu/design-bar';
import { partName } from './names.svelte';
import { isMade } from './references';

/** Whether the user can say of `part` that they buy it, or that they do not: not of one that is cut to be printed, nor of its pieces (F-803). */
export const canBuy = (part: PartView): boolean => (isMade(part) || part.not_printed === true) && part.piece?.number === undefined && (part.printed_as ?? []).length === 0;

const buyId = (part: string) => `part.buy.${part}`;

/** What `set_target` is called with, and the name of the step in the history. */
export function buyCall(part: string, bought: boolean): { input: Record<string, unknown>; label: string } {
  return { input: { part, bought }, label: t(bought ? 'edit.buyPart' : 'edit.printPart', { part: partName(part) }) };
}

/** Registers the action for every part it is for, and returns what takes it out again. */
export function registerNotPrinted(actions: Actions, core: CoreState): () => void {
  const why = (): MessageKey | null => lockedBy(core);
  const removes = core.parts.filter(canBuy).map(({ id, not_printed: bought = false }) =>
    actions.register({
      id: buyId(id),
      label: () => 'part.buy',
      title: () => (bought ? 'part.printTitle' : 'part.buyTitle'),
      params: () => ({ part: partName(id) }),
      pressed: () => bought,
      enabled: () => core.recovery === null && why() === null,
      why,
      run: () => {
        const { input, label } = buyCall(id, !bought);
        // The button names what changes, so it is the click `set_target` waits for (F-209).
        void core.edit('set_target', input, label, true);
      },
    }),
  );
  return () => removes.forEach((remove) => remove());
}

/** What the right-click menu offers for a part that is selected as a whole, by the ids of the actions (F-120). */
export function buyEntries(actions: Actions, core: CoreState): string[] {
  const [only, more] = core.selectedRefs;
  if (only?.kind !== 'part' || more) return [];
  return [buyId(only.part)].filter((id) => actions.has(id));
}
