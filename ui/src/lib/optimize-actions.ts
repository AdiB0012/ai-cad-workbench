// The actions of "Optimize for printing" (F-505, F-506): the button of Print
// prep's tool bar, its tab, and one for each part's row in Checks. Each is a
// registered action, so the palette lists it (NF-20).
import type { Actions } from './actions';
import type { CoreState } from './core-state.svelte';
import { t, type MessageKey } from './i18n/index.svelte';
import { partName } from './names.svelte';
import { cannotOptimize, changeCount } from './optimize';
import { partShown } from './print-prep';
import type { View } from './view.svelte';

/** Opens the tab, and looks for the best way to print `part` unless it is there already. */
async function open(core: CoreState, view: View, part: string): Promise<void> {
  view.showOptimize();
  view.optimized = null;
  if (core.partInView?.id !== part) await core.selectTarget({ part: { part } }, false);
  if (core.optimize?.part !== part) await core.startOptimizing(part);
}

/** Applies what is in the preview as one undo step. */
async function apply(core: CoreState, view: View): Promise<void> {
  const part = core.optimize?.part;
  if (part === undefined) return;
  if (!(await core.acceptOptimization(t('optimize.step', { part: partName(part) })))) return;
  view.optimized = { part, revision: core.project?.revision ?? 0 };
}

export function registerOptimizeActions(actions: Actions, core: CoreState, view: View): void {
  const part = () => partShown(core, view)?.id;
  const why = (): MessageKey | null => {
    const id = part();
    if (id === undefined) return core.parts.length > 0 ? 'prep.whyPickPart' : 'prep.whyNoPart';
    return cannotOptimize(core, id);
  };
  actions.register({
    id: 'prep.optimize',
    label: () => 'optimize.button',
    title: () => (part() === undefined ? 'optimize.start' : 'optimize.startTitle'),
    params: () => ({ part: partName(part() ?? '') }),
    enabled: () => why() === null,
    why,
    run: () => void open(core, view, part()!),
  });
  actions.register({
    id: 'prep.showOptimize',
    label: () => 'optimize.button',
    title: () => 'optimize.tabTitle',
    palette: false,
    pressed: () => view.showsOptimize,
    run: () => view.showOptimize(),
  });
  actions.register({
    id: 'optimize.apply',
    label: () => {
      const count = core.optimize ? changeCount(core.optimize) : 0;
      return count === 1 ? 'optimize.applyOne' : 'optimize.apply';
    },
    title: () => 'optimize.applyTitle',
    params: () => ({ count: String(core.optimize ? changeCount(core.optimize) : 0) }),
    enabled: () => core.optimize?.previewing === true && core.pending === 0,
    run: () => void apply(core, view),
  });
  actions.register({
    id: 'optimize.discard',
    label: () => (core.optimize?.searching ? 'optimize.stop' : core.optimize?.previewing ? 'optimize.discard' : 'optimize.close'),
    title: () => 'optimize.discardTitle',
    params: () => ({ part: partName(core.optimize?.part ?? '') }),
    enabled: () => core.optimize !== null,
    run: () => void core.endOptimizing(),
  });
  // In another mode, or behind another tab, a small card over the model says that the preview waits.
  actions.register({
    id: 'optimize.show',
    label: () => 'optimize.show',
    title: () => 'optimize.showTitle',
    palette: false,
    enabled: () => core.optimize !== null,
    run: () => view.showOptimize(),
  });
  // The main load is chosen where the ways to lie are compared (F-506).
  actions.register({
    id: 'optimize.load',
    label: () => 'optimize.load',
    title: () => 'optimize.loadTitle',
    params: () => ({ part: partName(core.optimize?.part ?? '') }),
    palette: false,
    enabled: () => core.optimize !== null,
    run: () => view.show({ part: core.optimize!.part, check: 'orientation' }),
  });
}

/** Registers "Optimize for printing" of each part, for its checks, and returns what takes them out again. */
export function registerOptimizeRows(actions: Actions, core: CoreState, view: View): () => void {
  const removes = core.parts.map(({ id }) =>
    actions.register({
      id: `optimize.start.${id}`,
      label: () => 'optimize.start',
      title: () => 'optimize.startTitle',
      params: () => ({ part: partName(id) }),
      enabled: () => cannotOptimize(core, id) === null,
      why: () => cannotOptimize(core, id),
      run: () => void open(core, view, id),
    }),
  );
  return () => removes.forEach((remove) => remove());
}
