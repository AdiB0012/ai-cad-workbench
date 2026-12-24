// The actions of the project plan (F-901): opening it, and starting an
// entry of it with the assistant or by hand. They belong to the window, so
// the palette has them while the plan is closed (NF-20). It offers what
// comes next; any other entry starts from its row in the plan.
import type { Actions } from './actions';
import type { CoreState } from './core-state.svelte';
import { t, type MessageKey } from './i18n/index.svelte';
import { lockedBy, openTool } from './menu/design-bar';
import type { EditMenu } from './menu/edit-menu.svelte';
import { requestFor, setItem, toBeBuilt } from './project-plan';
import type { View } from './view.svelte';

/** Why the plan cannot be edited now: as every hand edit, and while a plan the assistant proposed waits for the user. */
export function planLocked(core: CoreState): MessageKey | null {
  return lockedBy(core) ?? (core.chat.waiting === 'project_plan' ? 'projectPlan.proposalWaits' : null);
}

export function registerPlanActions(actions: Actions, core: CoreState, view: View): void {
  actions.register({
    id: 'project.plan.toggle',
    label: () => 'projectPlan.title',
    title: () => (view.planOpen ? 'projectPlan.close' : 'projectPlan.open'),
    enabled: () => core.project !== null && core.recovery === null,
    pressed: () => view.planOpen,
    run: () => (view.planOpen = !view.planOpen),
  });
}

/** Makes the planned part `part`, which takes the plan's name, unless it is there, and opens the form for its first shape. */
async function byHand(tools: { actions: Actions; view: View; menu: EditMenu }, core: CoreState, part: string, name: string): Promise<void> {
  const { menu, view } = tools;
  if (!core.parts.some((p) => p.id === part)) {
    menu.sending = true;
    const result = await core.edit('create_part', { part }, t('edit.addPart', { part: name }));
    menu.sending = false;
    if (!result?.ok) return;
  }
  await core.selectTarget({ part: { part } }, false);
  view.planOpen = false;
  openTool(tools, 'sketch');
}

/** Registers what each entry of the plan can start, and returns what takes it out again. */
export function registerPlanRows(actions: Actions, core: CoreState, view: View, menu: EditMenu): () => void {
  const removes = core.plan.items.flatMap((item) => {
    const { id, task, name } = item;
    // A button keeps its action while the plan changes, so each one reads the entry as it is now.
    const now = () => core.plan.items.find((item) => item.id === id);
    const shared = { params: () => ({ name: now()?.name ?? name }), palette: core.plan.next.includes(id) };
    if (task) {
      return [
        actions.register({
          id: `project.plan.done.${id}`,
          label: () => 'projectPlan.done',
          title: () => 'projectPlan.doneTitle',
          ...shared,
          enabled: () => now()?.done === false && planLocked(core) === null,
          why: () => planLocked(core),
          run: () => void core.editPlan(setItem(id, { done: true }), t('edit.plan.done', shared.params())),
        }),
      ];
    }
    if (!toBeBuilt(item, core.parts)) {
      return [
        actions.register({
          id: `project.plan.show.${id}`,
          label: () => 'projectPlan.show',
          title: () => 'projectPlan.showTitle',
          ...shared,
          run: () => {
            void core.selectTarget({ part: { part: id } }, false);
            view.frame(id, null);
          },
        }),
      ];
    }
    return [
      actions.register({
        id: `project.plan.assistant.${id}`,
        label: () => 'projectPlan.assistant',
        title: () => 'projectPlan.assistantTitle',
        ...shared,
        enabled: () => core.chat.model !== null,
        why: () => 'projectPlan.noModel',
        run: () => {
          const item = now();
          if (item) view.writeRequest(requestFor(item, t));
        },
      }),
      actions.register({
        id: `project.plan.byHand.${id}`,
        label: () => 'projectPlan.byHand',
        title: () => 'projectPlan.byHandTitle',
        ...shared,
        enabled: () => lockedBy(core) === null && !menu.sending,
        why: () => lockedBy(core),
        run: () => void byHand({ actions, view, menu }, core, id, shared.params().name),
      }),
    ];
  });
  return () => removes.forEach((remove) => remove());
}
