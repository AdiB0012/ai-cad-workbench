// The actions of the project plan (F-901): the two tabs of a project, Plan
// and Workspace, and starting an entry of the plan: with the assistant or by
// hand, or where the next step of its part is. They belong to the window, so
// the palette has them while the plan is closed (NF-20). It offers what
// comes next; any other entry starts from its row in the plan.
import type { Actions } from './actions';
import type { PlanItemView } from './core';
import type { CoreState } from './core-state.svelte';
import { goToBlocker } from './go-to-blocker';
import { t, type MessageKey } from './i18n/index.svelte';
import { lockedBy, openTool } from './menu/design-bar';
import type { EditMenu } from './menu/edit-menu.svelte';
import { partName } from './names.svelte';
import { stepOf } from './plan-page';
import { requestFor, setItem, toBeBuilt } from './project-plan';
import type { View } from './view.svelte';

/** Why the plan cannot be edited now: as every hand edit, and while a plan the assistant proposed waits for the user. */
export function planLocked(core: CoreState): MessageKey | null {
  return lockedBy(core) ?? (core.chat.waiting === 'project_plan' ? 'projectPlan.proposalWaits' : null);
}

export function registerPlanActions(actions: Actions, core: CoreState, view: View): void {
  const enabled = () => core.project !== null && core.recovery === null;
  actions.register({
    id: 'project.plan.open',
    label: () => 'projectPlan.title',
    title: () => 'projectPlan.open',
    enabled,
    pressed: () => view.planOpen,
    run: () => view.openPlan(),
  });
  actions.register({
    id: 'project.workspace',
    label: () => 'planPage.workspace',
    title: () => 'planPage.workspaceTitle',
    enabled,
    pressed: () => !view.planOpen,
    run: () => {
      view.planOpen = false;
    },
  });
  actions.register({
    id: 'project.plan.edit',
    label: () => (view.planOpen && view.planEditing ? 'planPage.editDone' : 'planPage.edit'),
    title: () => (view.planOpen && view.planEditing ? 'planPage.editDoneTitle' : 'planPage.editTitle'),
    enabled,
    run: () => {
      if (view.planOpen && view.planEditing) view.planEditing = false;
      else view.editPlan();
    },
  });
  actions.register({
    id: 'project.plan.continue',
    label: () => 'planPage.continue',
    title: () => 'planPage.continueTitle',
    enabled: () => enabled() && core.chat.messages.length > 0,
    run: () => {
      view.planOpen = false;
      view.showAssistant();
    },
  });
}

/** Goes to the workspace, to where the next step of the entry's part is. */
async function start(tools: { actions: Actions; view: View }, core: CoreState, item: PlanItemView): Promise<void> {
  const { to } = stepOf(core, item);
  if (to === null) return;
  if (to === 'print') {
    tools.actions.run(`prep.part.${item.id}`);
    return;
  }
  tools.view.planOpen = false;
  await core.selectTarget({ part: { part: item.id } }, false);
  goToBlocker({ ...tools, core }, item.id, to);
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
  const entries = core.plan.items.filter((item) => !item.task).map((item) => item.id);
  const ids = [...entries, ...core.parts.map((part) => part.id).filter((id) => !entries.includes(id))];
  // Each part on the page: one that exists shows in the workspace, any other one opens in the plan.
  const shows = ids.map((id) => {
    const exists = () => core.parts.some((part) => part.id === id);
    return actions.register({
      id: `project.plan.show.${id}`,
      label: () => (exists() ? 'projectPlan.show' : 'planPage.openEntry'),
      title: () => (exists() ? 'projectPlan.showTitle' : 'planPage.openEntry'),
      params: () => ({ name: core.plan.items.find((item) => item.id === id)?.name ?? partName(id) }),
      // The search finds the parts themselves.
      palette: false,
      run: () => {
        if (!exists()) return view.editPlan(id);
        void core.selectTarget({ part: { part: id } }, false);
        view.frame(id, null);
      },
    });
  });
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
      const step = () => stepOf(core, now() ?? item);
      return [
        actions.register({
          id: `project.plan.start.${id}`,
          label: () => step().button ?? 'projectPlan.show',
          title: () => step().title,
          ...shared,
          params: () => step().params,
          run: () => void start({ actions, view }, core, now() ?? item),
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
  return () => [...shows, ...removes].forEach((remove) => remove());
}
