// The parts the user prints with supports (F-900, F-504): the action that
// says so of a part, or takes it back. What supports hold is then no open
// finding, also a place that starts in mid-air. `print_with_supports` is a
// tool no model may call, and the right-click menu offers none a model may
// not (AC-23), so it is a button of the part in Checks, and in the palette
// (NF-20).
import type { Actions } from './actions';
import { heldBySupports } from './checks';
import type { PartChecks } from './core';
import type { CoreState } from './core-state.svelte';
import { t, type MessageKey } from './i18n/index.svelte';
import { lockedBy } from './menu/design-bar';
import { partName } from './names.svelte';

export const withSupportsId = (part: string): string => `part.supports.${part}`;

/** Whether the part has an open finding that supports would hold. */
export const needsSupports = ({ results, accepted }: PartChecks): boolean =>
  results.some(({ check, status }) => (status === 'warn' || status === 'fail') && heldBySupports(check) && !accepted.some((a) => a.check === check));

/** Registers the action for every part it says something of, and returns what takes it out again. `done` runs once the core answered. */
export function registerWithSupports(actions: Actions, core: CoreState, done: (part: string) => void = () => {}): () => void {
  const why = (): MessageKey | null => lockedBy(core);
  const removes = core.checks
    .filter((part) => part.with_supports || needsSupports(part))
    .map(({ part, with_supports: now }) =>
      actions.register({
        id: withSupportsId(part),
        label: () => (now ? 'checks.withdraw' : 'checks.withSupports'),
        title: () => (now ? 'checks.withSupports.backTitle' : 'checks.withSupportsTitle'),
        params: () => ({ part: partName(part) }),
        enabled: () => core.recovery === null && why() === null,
        why,
        run: () => {
          const label = t(now ? 'edit.withoutSupports' : 'edit.withSupports', { part: partName(part) });
          void core.edit('print_with_supports', { part, supports: !now }, label).then(() => done(part));
        },
      }),
    );
  return () => removes.forEach((remove) => remove());
}
