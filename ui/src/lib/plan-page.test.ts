// What the start page of a project says of its parts, and where its buttons
// lead (F-901).
import { afterEach, describe, expect, it } from 'vitest';
import { Actions } from './actions';
import type { CostsView, LifecycleStatus, PartView, PlanItemView, ProviderCosts } from './core';
import { CoreState } from './core-state.svelte';
import { createMockCore, MOCK_MODEL } from './core/mock';
import { setLocale } from './i18n/index.svelte';
import { EditMenu } from './menu/edit-menu.svelte';
import { followAction, registerPlanActions, registerPlanRows } from './plan-actions';
import { aboutProject, cardNote, monthCost, pageParts, progressOf, stepOf, stepTitle, upcoming, type PagePart } from './plan-page';
import { registerPrintRows } from './print-actions';
import { View } from './view.svelte';

afterEach(() => setLocale('en'));

/** A window on a mocked project, with the actions of its plan. No model is connected unless one is named. */
async function open(project = 'rc-f1', connected: string | null = null) {
  const mock = createMockCore(undefined, undefined, undefined, connected);
  const core = new CoreState(mock);
  await core.start();
  await core.run('project_open', { folder: `/projects/${project}` });
  const [actions, view] = [new Actions(), new View()];
  registerPlanActions(actions, core, view);
  registerPrintRows(actions, core, view);
  registerPlanRows(actions, core, view, new EditMenu());
  const entry = (id: string) => core.plan.items.find((item) => item.id === id)!;
  return {
    mock,
    core,
    actions,
    view,
    entry,
    part: (id: string) => core.parts.find((part) => part.id === id)!,
    parts: () => pageParts(core.plan, core.parts),
    step: (id: string) => stepOf(core, entry(id)),
  };
}

const at = (...statuses: LifecycleStatus[]) => statuses.map((status, i) => ({ id: `p${i}`, name: `P${i}`, status, item: null, part: null }) as PagePart);

describe('how far the parts of a project are', () => {
  it('counts each part once, those of the plan first and its tasks not at all', async () => {
    const { core, parts } = await open('planned-car');
    expect(parts().map(({ id, status }) => [id, status])).toEqual([
      ['chassis', 'modeled'],
      ['motor_mount', 'planned'],
      ['servo_mount', 'planned'],
      ['nose', 'checked'],
      ['front_wing', 'planned'],
      ['rear_wing', 'planned'],
      ['body_shell', 'planned'],
      ['wheel', 'checked'],
    ]);
    // The part's own name counts once it exists (D-03).
    expect(parts()[0]!.name).toBe(core.parts.find((part) => part.id === 'chassis')!.name);
    // Without a plan, they are the parts of the project.
    const bare = await open('gearbox');
    expect(bare.parts().map((part) => part.id)).toEqual(bare.core.parts.map((part) => part.id));
  });

  it('names every status, and says 100 % only when no part is left', () => {
    expect(progressOf([])).toEqual({ total: 0, confirmed: 0, percent: 0, open: [] });
    expect(progressOf(at('fit_confirmed', 'printed', 'planned', 'planned'))).toEqual({
      total: 4,
      confirmed: 1,
      percent: 25,
      open: [{ status: 'planned', count: 2 }, { status: 'printed', count: 1 }],
    });
    const many = at(...Array.from({ length: 300 }, () => 'fit_confirmed' as const));
    expect(progressOf(many)).toMatchObject({ percent: 100, open: [] });
    expect(progressOf([...many, ...at('checked')])).toMatchObject({ confirmed: 300, percent: 99 });
  });

  it('says in a line what the project is', async () => {
    const { core, parts } = await open();
    const line = '16 parts · 1 of 3 tasks done · Bambu Lab P1S · PLA';
    expect(aboutProject(core, parts())).toBe(line);
    // It names the opening before this one, so the first one has none.
    const [item] = core.recent.items;
    core.recent = { ...core.recent, items: [{ ...item!, opened_before: '2025-03-04T10:00:00Z' }] };
    expect(aboutProject(core, parts())).toBe(`${line} · last session Mar 4, 2025`);
    const bare = await open('no-target');
    expect(aboutProject(bare.core, bare.parts())).toBe(`${bare.core.parts.length} parts`);
  });
});

describe('what to do on an entry of the plan', () => {
  it('names the step of each part, and says why', async () => {
    const { step, entry, core } = await open();
    const says = (id: string) => {
      const one = step(id);
      return [stepTitle(one), one.button, one.to === 'print' ? 'print' : (one.to?.kind ?? null)];
    };
    expect(says('receiver_box')).toEqual(['Report how Receiver box fitted', 'planPage.start.report', 'print']);
    expect(step('receiver_box').about).toBe('Printed on Dec 22, 2026. Its fits come from the default fit table, so your report shows whether that table holds for your printer.');
    expect(says('motor_mount')).toEqual(['Fix Motor mount: Overhang 62°', 'planPage.start.finding', 'finding']);
    expect(says('rear_axle_carrier')).toEqual(['Reprint Rear axle carrier', 'planPage.start.print', 'print']);
    expect(step('rear_axle_carrier').about).toBe('Changed since the print: Set axle_bore = 8.2 mm');
    expect(says('servo_tray')).toEqual(['Print Servo tray', 'planPage.start.print', 'print']);
    expect(step('servo_tray').about).toBe('Bambu Lab P1S · PLA');
    expect(says('steering_rack_mount')).toEqual(['Get Steering rack mount ready to print', 'planPage.start.print', 'print']);
    // A task and a part to be built have buttons of their own.
    expect(says('body_loft')).toEqual(['Agree on the body loft', null, null]);
    expect(says('nose_cone')).toEqual(['Build Nose cone', null, null]);
    expect(stepOf(core, { ...entry('nose_cone'), name: '<b>Nose</b>' }).params).toEqual({ name: '<b>Nose</b>' });
  });

  it('puts what stops a part before its findings, and those before its prints', async () => {
    const { core, entry, part } = await open();
    const with_ = (lifecycle: Partial<PartView['lifecycle']>, more: Partial<PartView> = {}) => {
      const was = part('receiver_box');
      const changed = { ...was, ...more, lifecycle: { ...was.lifecycle, ...lifecycle } };
      const one = stepOf({ ...core, parts: [changed], checks: core.checks, plan: core.plan } as unknown as CoreState, entry('receiver_box'));
      return [stepTitle(one), one.about];
    };
    const next = (...blockers: PartView['lifecycle']['next']['blockers']) => ({ next: { step: 'checked' as const, blockers } });
    const finding = { kind: 'finding', check: 'overhang', outcome: 'warn' } as const;
    expect(with_({ status: 'planned', failed: true, ...next({ kind: 'does_not_rebuild' }, finding) })).toEqual([
      'Mend Receiver box',
      'It does not rebuild. The app looks for fixes that work.',
    ]);
    expect(with_({ status: 'modeled', ...next({ kind: 'no_target' }) })[0]).toBe('Choose a printer and material for Receiver box');
    expect(with_({ status: 'modeled', ...next(finding, { ...finding, check: 'min_wall' }) })[0]).toBe('Fix 2 findings on Receiver box');
    // A changed print is named beside what holds the part, and is not the step itself.
    expect(with_({ status: 'modeled', outdated: true, ...next(finding) })[1]).toMatch(/^Changed since the print/);
  });

  it('has a part printed for another material printed again, after the work', async () => {
    const { core, step } = await open();
    expect(core.plan.next[0]).toBe('receiver_box');
    expect((await core.edit('set_target', { part: 'receiver_box', material: 'petg' }, 'PETG', true))?.ok).toBe(true);
    await expect.poll(() => core.parts.find((part) => part.id === 'receiver_box')?.prints[0]?.other_target).toBe(true);
    expect(core.parts.find((part) => part.id === 'receiver_box')?.lifecycle.status).toBe('printed');
    expect(core.plan.next.slice(0, 2)).toEqual(['motor_mount', 'body_loft']);
    // It comes among the parts to print, in the plan's order.
    expect(core.plan.next.indexOf('receiver_box')).toBeGreaterThan(core.plan.next.indexOf('front_wing'));
    expect(stepTitle(step('receiver_box'))).toBe('Print Receiver box again');
    expect(step('receiver_box').about).toContain('Printed on another printer or in another material.');
    // What the checks find for the new material is said, too.
    const part = core.parts.find((part) => part.id === 'receiver_box')!;
    const found = { ...part, lifecycle: { ...part.lifecycle, warnings: 2 } };
    const at = { ...core, parts: [found], checks: core.checks, plan: core.plan } as unknown as CoreState;
    expect(stepOf(at, core.plan.items.find((item) => item.id === part.id)!).about).toMatch(/ 2 warnings\.$/);
  });

  it('lists what comes after the first entry, and what the rest waits for', async () => {
    const { core } = await open();
    expect(core.plan.next.slice(0, 3)).toEqual(['receiver_box', 'motor_mount', 'body_loft']);
    expect(upcoming(core.plan).map(({ item, held }) => [item.id, held])).toEqual([['motor_mount', null], ['body_loft', null]]);
    // Fewer entries are free than fit: the ones that wait follow, each with what for.
    const plan = { ...core.plan, next: ['body_loft'] };
    expect(upcoming(plan, 3).map(({ item, held }) => [item.id, held])).toEqual([
      ['nose_cone', 'Waits for an answer: Split the nose in 3 or 4 pieces?'],
      ['rear_wing', 'Waits for: Agree on the body loft'],
      ['diffuser', 'Waits for: Agree on the body loft'],
    ]);
    expect(upcoming({ ...plan, next: [], items: [] })).toEqual([]);
  });
});

describe('what a part says in its column', () => {
  const texts = (one: Awaited<ReturnType<typeof open>>) => Object.fromEntries(one.parts().map((part) => [part.id, cardNote(part, one.core)]));

  it('marks what waits for the user', async () => {
    expect(texts(await open())).toEqual({
      nose_cone: { text: 'Split the nose in 3 or 4 pieces?', due: true },
      rear_wing: { text: 'Waits for: Agree on the body loft', due: false },
      diffuser: { text: 'Waits for: Agree on the body loft', due: false },
      sidepod_left: { text: 'Battery: 2S 4000 or 5000 mAh?', due: true },
      sidepod_right: { text: 'Battery: 2S 4000 or 5000 mAh?', due: true },
      motor_mount: { text: '1 warning', due: true },
      front_wing: { text: '1 warning', due: true },
      rear_axle_carrier: { text: 'Reprint needed', due: true },
      steering_rack_mount: { text: 'No warnings', due: false },
      engine_cover: { text: 'No warnings', due: false },
      gear_cover: { text: 'Bambu Lab P1S · PLA', due: false },
      servo_tray: { text: 'Bambu Lab P1S · PLA', due: false },
      receiver_box: { text: 'Report the fit', due: true },
      chassis_tub: { text: 'Printed Dec 22, 2026', due: false },
      front_axle_carrier: { text: 'Printed Dec 22, 2026', due: false },
      battery_strap: { text: 'Printed Dec 22, 2026', due: false },
    });
  });

  it('says of a planned part what the plan says of it, and nothing where nobody said anything', () => {
    const item = { id: 'halo', name: 'Halo', note: null, asks: [], waits_for: [] } as unknown as PlanItemView;
    const planned = (note: string | null): PagePart => ({ id: 'halo', name: 'Halo', status: 'planned', item: { ...item, note }, part: null });
    const core = { plan: { items: [], questions: [] } } as unknown as CoreState;
    expect(cardNote(planned(null), core)).toBeNull();
    expect(cardNote(planned('Round <b>tube</b>'), core)).toEqual({ text: 'Round <b>tube</b>', due: false });
  });
});

describe('where a click on the page leads', () => {
  it('a part shows in the workspace, and a planned one opens in the plan', async () => {
    const { core, actions, view } = await open();
    view.openPlan();
    actions.run('project.plan.show.diffuser');
    expect([view.planOpen, view.planEditing, view.planEntry]).toEqual([true, true, 'diffuser']);
    actions.run('project.plan.edit');
    expect([view.planOpen, view.planEditing]).toEqual([true, false]);
    actions.run('project.plan.show.engine_cover');
    await expect.poll(() => core.selectedRefs).toMatchObject([{ part: 'engine_cover' }]);
    expect(view.planOpen).toBe(false);
  });

  it('a finding leads to its row, and a fit to report to Print prep', async () => {
    const { actions, view } = await open();
    view.openPlan();
    actions.run('project.plan.start.motor_mount');
    await expect.poll(() => view.reveal).toMatchObject({ part: 'motor_mount', check: 'overhang' });
    expect(view.planOpen).toBe(false);
    view.openPlan();
    actions.run('project.plan.start.receiver_box');
    await expect.poll(() => view.mode).toBe('print');
    expect(view.planOpen).toBe(false);
  });

  it('the two tabs say which one is open', async () => {
    const { actions, view } = await open();
    const pressed = () => ['project.plan.open', 'project.workspace'].map((id) => actions.get(id).pressed!());
    expect(pressed()).toEqual([false, true]);
    actions.run('project.plan.open');
    expect(pressed()).toEqual([true, false]);
    // The open tab leaves what stands there as it is. Opened again, the plan starts at the overview.
    actions.run('project.plan.edit');
    view.togglePanel('assistant');
    actions.run('project.plan.open');
    expect([view.planEditing, view.shows('assistant')]).toEqual([true, 'open']);
    actions.run('project.workspace');
    expect(pressed()).toEqual([false, true]);
    actions.run('project.plan.open');
    expect([view.planEditing, view.shows('assistant')]).toEqual([false, 'hidden']);
  });

  it('builds the ticked parts together, on Agent, and says why it cannot', async () => {
    const { actions, core, mock, view } = await open('rc-f1', MOCK_MODEL);
    view.openPlan();
    const together = actions.get('project.plan.together');
    const says = () => [together.enabled!(), together.why!()];
    expect(says()).toEqual([false, 'planPage.togetherTwo']);
    view.planTicks = new Set(['rear_wing']);
    expect(says()).toEqual([false, 'planPage.togetherTwo']);
    // A part with a shape is not built again, also when it got one since it was ticked.
    view.planTicks = new Set(['rear_wing', 'servo_tray', 'gone']);
    expect(says()).toEqual([false, 'planPage.togetherTwo']);
    view.planTicks = new Set(['rear_wing', 'nose_cone']);
    expect(says()).toEqual([true, null]);
    expect(together.params!()).toEqual({ count: '2' });

    actions.run('project.plan.together');
    // In the plan's order, whatever was ticked first.
    expect(view.request).toBe('Build these parts from the project plan, each as a stage of its own: Nose cone (id nose_cone), Rear wing (id rear_wing).');
    expect([view.planOpen, view.planChat, view.planTicks.size]).toEqual([true, true, 0]);
    await expect.poll(() => core.chat.mode).toBe('agent');
    // On Agent already, the switch stays.
    view.planTicks = new Set(['rear_wing', 'nose_cone']);
    actions.run('project.plan.together');
    expect(mock.calls.filter((call) => call.command === 'chat_mode')).toHaveLength(1);

    // More than a plan has stages, or a model that can do no run.
    await core.editPlan((plan) => ({ ...plan, items: Array.from({ length: 21 }, (_, n) => ({ id: `rib_${n}` })) }), 'Plan');
    view.planTicks = new Set(core.plan.items.map((item) => item.id));
    expect(says()).toEqual([false, 'planPage.togetherMost']);
    view.planTicks = new Set(['rib_0', 'rib_1']);
    expect(says()).toEqual([true, null]);
    core.chat = { ...core.chat, can_run: false };
    expect(says()).toEqual([false, 'work.needsModel']);
    core.chat = { ...core.chat, model: null };
    expect(says()).toEqual([false, 'projectPlan.noModel']);
  });

  it('nothing looks for fixes while a change waits', async () => {
    const { core, view } = await open('broken');
    await core.editPlan((plan) => ({ ...plan, items: [{ id: 'motor_mount' }, { id: 'spur_gear' }] }), 'Plan');
    const actions = new Actions();
    registerPlanRows(actions, core, view, new EditMenu());
    const start = () => [actions.isEnabled('project.plan.start.motor_mount'), actions.get('project.plan.start.motor_mount').why!()];
    expect(stepTitle(stepOf(core, core.plan.items[0]!))).toBe('Mend Motor mount');
    expect(start()).toEqual([true, null]);
    actions.run('project.plan.start.motor_mount');
    await expect.poll(() => core.fixes?.fixes.length).toBeGreaterThan(0);
    await core.previewFix(0);
    await expect.poll(() => core.pendingChange).not.toBeNull();
    expect(start()).toEqual([false, 'design.waiting']);
    // The other steps only lead somewhere.
    expect(actions.isEnabled('project.plan.start.spur_gear')).toBe(true);
  });

  it('what the palette runs over the plan shows where it acts', () => {
    const after = (id: string) => {
      const view = new View();
      view.openPlan();
      followAction(view, id);
      return [view.planOpen, view.shows('assistant')];
    };
    const plan = [true, 'hidden'];
    const beside = [true, 'open'];
    const workspace = [false, 'open'];
    for (const id of ['theme.dark', 'edit.undo', 'project.plan.done.coupon', 'model.pick.anthropic.claude-sonnet-5-5', 'fits.coupon', 'panel.resetSizes']) {
      expect(after(id), id).toEqual(plan);
    }
    for (const id of ['chat.attach', 'chats.menu', 'cost.menu', 'model.menu']) expect(after(id), id).toEqual(beside);
    // What nobody named acts in the workspace.
    for (const id of ['checks.accept.nose.overhang', 'layout.explode', 'part.eye.nose', 'viewport.measure', 'fits.apply', 'models.new']) {
      expect(after(id), id).toEqual(workspace);
    }
    // In the workspace, nothing changes.
    const view = new View();
    followAction(view, 'cost.menu');
    expect([view.planOpen, view.planChat]).toEqual([false, false]);
  });
});

describe('what the assistant cost this month (F-305)', () => {
  const cost = (cost_usd: number, unpriced_tokens = 0) => ({ month: { cost_usd, unpriced_tokens } }) as ProviderCosts;
  const costs = (month: string | null, ...providers: ProviderCosts[]) => ({ month, providers }) as CostsView;

  it('adds up every provider, with the tokens nobody has a price for', () => {
    expect(monthCost(costs('2026-12', cost(3.1), cost(0.4, 1200)))).toEqual({ cost_usd: 3.5, unpriced_tokens: 1200 });
    expect(monthCost(costs('2026-12'))).toEqual({ cost_usd: 0, unpriced_tokens: 0 });
    // Nothing is said before the core has read its ledger.
    expect(monthCost(costs(null, cost(3.1)))).toBeNull();
  });
});
