import { expect, test, type Page } from '@playwright/test';
import type { MockReply } from '../src/lib/core/mock';
import { expectReason, heldReply, open, steps } from './app';

// The assistant that works through a bigger goal alone (F-215): the switch
// above the message box, the choice on the plan card, and the card of a run
// with its questions and the stages the user keeps (F-205).

const assistant = (page: Page) => page.getByRole('complementary', { name: /^(Assistant|Assistent)$/ });
const box = (page: Page) => assistant(page).getByRole('textbox', { name: 'Message to the assistant' });
const plans = (page: Page) => assistant(page).getByRole('region', { name: 'Plan from the assistant' });
const run = (page: Page) => assistant(page).getByRole('region', { name: 'The assistant works alone' });
const way = (page: Page) => plans(page).last().getByTestId('plan-build');
const explained = (page: Page) => page.getByRole('tooltip');

/** A tool call of a scripted reply, as the core has run it. */
const call = (tool: string, input: unknown) => ({ id: 'call-1', tool, input, state: 'ok' as const, code: null, detail: null });
const sets = (name: string, value: string): MockReply => ({ pieces: ['Built.'], calls: [call('set_parameter', { name, value })] });

/** A mount in three stages of 40 calls: the ribs stand on the base, and the clamp by itself. */
const PLAN = {
  summary: 'A mount with ribs and a clamp',
  steps: ['The base', 'Ribs on it', 'A clamp'],
  assertions: [{ id: 'thick', kind: 'size', part: 'motor_mount', axis: 'Z', min_mm: 1, max_mm: 50 }],
  stages: [
    { id: 'base', builds: 'A thicker base', parts: ['motor_mount'], call_count: 14 },
    { id: 'ribs', builds: 'Two ribs on the base', parts: ['motor_mount'], needs: ['base'], call_count: 14 },
    { id: 'clamp', builds: 'The clamp for the cable', call_count: 12 },
  ],
};

async function openGearbox(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await page.getByRole('complementary').locator('[data-action="project.open"]').click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
  return opened;
}

const script = (page: Page, ...replies: MockReply[]) =>
  page.evaluate((all) => all.forEach((reply) => window.__acwMockCore?.scriptReply(reply)), replies);

/** Sends a request, which the model answers with `plan`. */
async function planned(page: Page, plan: unknown, ...then: MockReply[]) {
  await script(page, { pieces: ['Here is the plan.'], calls: [call('submit_plan', plan)] }, ...then);
  await box(page).fill('Build it.');
  await box(page).press('Enter');
  await expect(plans(page).last()).toHaveAttribute('data-state', 'proposed');
}

const sent = (page: Page, command: string) =>
  page.evaluate((c) => window.__acwMockCore?.calls.filter((made) => made.command === c).map((made) => made.args) ?? [], command);

const WORDS = {
  English: {
    Auto: 'You just say what you want. Simple tasks go to Assistant, complex ones to Agent.',
    Assistant: 'It plans one job, you say yes, and you accept each change.',
    Agent: 'You approve the plan and a cost limit once, then it works through it alone.',
  },
  Deutsch: {
    Auto: 'Einfache Aufgaben gehen an Assistent, komplexe an Agent.',
    Assistent: 'Er plant eine Aufgabe, Sie sagen Ja und übernehmen jede Änderung.',
    Agent: 'Sie geben den Plan und eine Kostengrenze einmal frei',
  },
};

for (const [language, words] of Object.entries(WORDS)) {
  test(`each way to work explains itself to the mouse and to the keyboard, in ${language}`, async ({ page }) => {
    const { errors, outside } = await openGearbox(page);
    if (language === 'Deutsch') {
      await page.keyboard.press('Control+K');
      await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill(language);
      await page.keyboard.press('Enter');
      await expect(page.locator('html')).toHaveAttribute('lang', 'de');
    }
    const ways = page.getByRole('group', { name: language === 'Deutsch' ? 'Wie der Assistent arbeitet' : 'How the assistant works' });
    const buttons = ways.getByRole('button');
    await expect(buttons).toHaveText(Object.keys(words));
    await expect(ways.getByRole('button', { pressed: true })).toHaveText('Auto');
    for (const [name, text] of Object.entries(words)) {
      await ways.getByRole('button', { name, exact: true }).hover();
      await expect(explained(page).locator('strong')).toHaveText(name);
      await expect(explained(page)).toContainText(text);
      // The switch is low in the window: the card stands above it, whole.
      const card = (await explained(page).boundingBox())!;
      expect(card.y).toBeGreaterThanOrEqual(0);
      expect(card.y + card.height).toBeLessThanOrEqual((await ways.boundingBox())!.y);
    }
    await page.mouse.move(10, 300);
    await expect(explained(page)).toHaveCount(0);

    await buttons.first().focus();
    await page.keyboard.press('Shift+Tab');
    for (const [i, [name, text]] of Object.entries(words).entries()) {
      await page.keyboard.press('Tab');
      await expect(buttons.nth(i)).toBeFocused();
      await expect(explained(page).locator('strong')).toHaveText(name);
      await expect(buttons.nth(i)).toHaveAccessibleDescription(new RegExp(text.slice(0, 30)));
    }
    // Escape takes the card, and Enter picks the way that has the focus.
    await page.keyboard.press('Escape');
    await expect(explained(page)).toHaveCount(0);
    await page.keyboard.press('Enter');
    await expect(ways.getByRole('button', { pressed: true })).toHaveText('Agent');
    expect(await sent(page, 'chat_mode')).toEqual([{ mode: 'agent' }]);
    expect(errors).toEqual([]);
    expect(outside).toEqual([]);
  });
}

test('the plan card says which way Auto picked, and the user can take the other', async ({ page }) => {
  await openGearbox(page);
  await planned(page, PLAN, { pieces: ['Building.'], calls: [] });
  await expect(way(page).getByRole('button', { pressed: true })).toHaveText('Agent');
  await expect(page.getByTestId('plan-way')).toHaveText('Auto picked Agent: the plan is long and has several stages.');
  await expect(way(page).getByRole('list', { name: 'Stages' }).getByRole('listitem')).toHaveText([/A thicker base/, /Two ribs on the base/, /The clamp for the cable/]);
  // Three times what one request may take, until the user sets something else.
  const cost = way(page).getByRole('spinbutton', { name: 'At most, in US dollars' });
  const minutes = way(page).getByRole('spinbutton', { name: 'At most, in minutes' });
  await expect(cost).toHaveValue('6');
  await expect(minutes).toHaveValue('45');
  const start = plans(page).getByRole('button', { name: 'Approve and start' });
  await cost.fill('0');
  await expect(start).toBeDisabled();
  await expect(start).toHaveAttribute('title', /Set what the run may take/);
  await cost.fill('');
  await expect(start).toBeDisabled();

  await way(page).getByRole('button', { name: 'Assistant' }).click();
  await expect(page.getByTestId('plan-way')).toHaveText('You changed it for this plan.');
  await expect(cost).toHaveCount(0);
  await plans(page).getByRole('button', { name: 'Approve and build' }).click();
  await expect(plans(page)).not.toHaveAttribute('data-state', 'proposed');
  expect(await sent(page, 'chat_run')).toEqual([]);
  expect(await sent(page, 'chat_approve')).toEqual([{ plan: 2, edited: null }]);
  await expect(run(page)).toHaveCount(0);
});

test('a short plan is built in one go, and gets its stages first when the user wants it built alone', async ({ page }) => {
  await openGearbox(page);
  const { stages: _, ...short } = PLAN;
  await planned(page, short, { pieces: ['In stages.'], calls: [call('submit_plan', PLAN)] });
  await expect(way(page).getByRole('button', { pressed: true })).toHaveText('Assistant');
  await expect(page.getByTestId('plan-way')).toContainText('Auto picked Assistant');
  await way(page).getByRole('button', { name: 'Agent' }).click();
  await expect(way(page)).toContainText('This plan has no stages yet.');
  await plans(page).getByRole('button', { name: 'Plan it in stages' }).click();
  await expect(plans(page)).toHaveCount(2);
  await expect(plans(page).first()).toHaveAttribute('data-state', 'set_aside');
  await expect(assistant(page).getByText('Plan it in stages, so that you can build it alone.')).toBeVisible();
  await expect(plans(page).last().getByRole('list', { name: 'Stages' })).toBeVisible();
  expect(await sent(page, 'chat_approve')).toEqual([]);
});

test('a run builds the stages, leaves a question, and each is kept or rejected by itself', async ({ page }) => {
  const { errors, outside } = await openGearbox(page);
  const question = { question: 'How thick is the cable?', default: '5 mm', options: ['4 mm', '6 mm'] };
  await planned(page, PLAN);
  const base = await heldReply(page, sets('base_t', '6 mm'));
  await script(page, sets('mount_h', '45 mm'), { pieces: ['One thing first.'], stage: { state: 'asked', questions: [question] } });
  await plans(page).getByRole('button', { name: 'Approve and start' }).click();
  expect(await sent(page, 'chat_run')).toEqual([{ plan: 2, edited: null, limits: { minutes: 45, cost_usd: 6 } }]);
  await expect(run(page)).toHaveAttribute('data-state', 'working');
  await expect(run(page).getByRole('status')).toHaveText('Stage 1 of 3');
  await expect(assistant(page).getByRole('heading', { name: 'Stage 1 of 3: A thicker base' })).toBeVisible();
  await expect(assistant(page).getByRole('button', { name: 'Stop', exact: true })).toBeVisible();
  await base();

  // What does not need the answer is built. Nothing is in the project yet.
  await expect(run(page)).toHaveAttribute('data-state', 'waiting');
  await expect(run(page).getByRole('status')).toHaveText('Waits for your answer');
  const stages = run(page).getByRole('list', { name: 'Stages' }).locator(':scope > li');
  await expect(stages).toHaveCount(3);
  await expect(stages.nth(0)).toHaveAttribute('data-state', 'built');
  await expect(stages.nth(1)).toHaveAttribute('data-state', 'built');
  await expect(stages.nth(2)).toHaveAttribute('data-state', 'asked');
  await expect(box(page)).toBeDisabled();
  await expect(run(page)).toContainText('what is not built yet is left out');

  const asked = run(page).getByRole('group', { name: 'Questions about: The clamp for the cable' });
  await asked.getByRole('radio', { name: '6 mm' }).check();
  await script(page, sets('boss_d', '9 mm'));
  await asked.getByRole('button', { name: 'Send answers' }).click();
  await expect(stages.nth(2)).toHaveAttribute('data-state', 'built');
  expect(await sent(page, 'chat_run_answer')).toEqual([{ stage: 2, answers: ['6 mm'] }]);
  await expect(assistant(page).getByRole('definition').filter({ hasText: '6 mm' })).toBeVisible();

  // The ribs stand on the base: they go with it, and the card says so before.
  const ticks = run(page).getByRole('checkbox');
  await expect(ticks).toHaveCount(3);
  await expect(stages.nth(0)).toContainText('Without it, these go too: Two ribs on the base');
  const keep = run(page).getByRole('button', { name: /^Accept \d of 3$/ });
  await expect(keep).toHaveText('Accept 3 of 3');
  await ticks.nth(0).uncheck();
  await expect(ticks.nth(1)).not.toBeChecked();
  await expect(keep).toHaveText('Accept 1 of 3');
  await ticks.nth(2).uncheck();
  await expect(keep).toBeDisabled();
  await expect(keep).toHaveAttribute('title', /Tick a stage to keep/);
  await ticks.nth(1).check();
  await expect(ticks.nth(0)).toBeChecked();
  await keep.click();
  await expect(run(page)).toHaveAttribute('data-state', 'decided');
  await expect(run(page).getByRole('status')).toHaveText('Finished: you kept 2 of 3 stages');
  await expect(stages.nth(2)).toHaveAttribute('data-state', 'rejected');
  await expect(plans(page)).toHaveAttribute('data-state', 'accepted');
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(steps(page).nth(0)).toContainText('Assistant: Two ribs on the base');
  await expect(steps(page).nth(1)).toContainText('Assistant: A thicker base');
  await expect(box(page)).toBeEnabled();
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a stop keeps what is finished, and the run goes on or ends', async ({ page }) => {
  await openGearbox(page);
  await planned(page, PLAN, sets('base_t', '6 mm'), { pieces: ['The ribs '], end: 'hang' });
  await plans(page).getByRole('button', { name: 'Approve and start' }).click();
  await expect(run(page).getByRole('status')).toHaveText('Stage 2 of 3');
  await assistant(page).getByRole('button', { name: 'Stop', exact: true }).click();
  await expect(run(page).getByRole('status')).toHaveText('Stopped, and waits for you');
  await expect(run(page).getByRole('button', { name: 'Accept 1 of 1' })).toBeEnabled();
  // The ribs do not hold their checks, so they are not ticked.
  await script(page, { ...sets('mount_h', '45 mm'), stage: { sound: false } }, { pieces: ['No.'], stage: { state: 'failed', failure: 'no_plan' } });
  await run(page).getByRole('button', { name: 'Go on' }).click();
  await expect(run(page).getByRole('status')).toHaveText('Waits for your review');
  await expect(run(page).getByRole('checkbox').nth(0)).toBeChecked();
  await expect(run(page).getByRole('checkbox').nth(1)).not.toBeChecked();
  await expect(run(page)).toContainText('Built, but not all its checks hold');
  await expect(run(page)).toContainText('Not built: the assistant made no plan for it');
  await expect(run(page).getByRole('button', { name: 'Go on' })).toHaveCount(0);
  await run(page).getByRole('button', { name: 'Reject all' }).click();
  await expect(run(page).getByRole('status')).toHaveText('Finished: you kept 0 of 3 stages');
  await expect(plans(page)).toHaveAttribute('data-state', 'rejected');
  await expect(page.locator('canvas')).toHaveAttribute('data-ghost', '0');
});

test('an answer after a stop waits for Go on, and a check to correct leaves its stage unticked', async ({ page }) => {
  await openGearbox(page);
  const question = { question: 'How thick is the cable?', default: '5 mm', options: [] };
  // The clamp is the first of the plan here. It asks, and is built last.
  const late = { ...PLAN, stages: [PLAN.stages[2], ...PLAN.stages.slice(0, 2)] };
  await planned(page, late, { pieces: ['First.'], stage: { state: 'asked', questions: [question] } }, { ...sets('base_t', '6 mm'), stage: { to_confirm: true } }, { pieces: ['The ribs '], end: 'hang' });
  await plans(page).getByRole('button', { name: 'Approve and start' }).click();
  await expect(run(page).getByRole('status')).toHaveText('Stage 3 of 3');
  await assistant(page).getByRole('button', { name: 'Stop', exact: true }).click();
  await expect(run(page).getByRole('status')).toHaveText('Stopped, and waits for you');
  const answer = run(page).getByRole('button', { name: 'Send answers' });
  await expect(answer).toHaveAttribute('title', /once you choose Go on/);
  await answer.click();
  const stages = run(page).getByRole('list', { name: 'Stages' }).locator(':scope > li');
  await expect(stages.nth(0)).toHaveAttribute('data-state', 'waiting');
  await expect(run(page).getByRole('status')).toHaveText('Stopped, and waits for you');
  expect(await sent(page, 'chat_go_on')).toEqual([]);

  // The clamp uses the base, which was built before it.
  await script(page, { ...sets('boss_d', '9 mm'), stage: { rests_on: ['base'] } }, sets('mount_h', '45 mm'));
  await run(page).getByRole('button', { name: 'Go on' }).click();
  await expect(run(page).getByRole('status')).toHaveText('Waits for your review');
  await expect(stages.nth(1)).toContainText('A check waits for your yes, on its plan further up');
  await expect(stages.nth(1)).toContainText('Without it, these go too: The clamp for the cable; Two ribs on the base');
  const ticks = run(page).getByRole('checkbox');
  for (const n of [0, 1, 2]) await expect(ticks.nth(n)).not.toBeChecked();
  await ticks.nth(0).check();
  await expect(ticks.nth(1)).toBeChecked();
  await run(page).getByRole('button', { name: 'Accept 2 of 3' }).click();
  await expect(run(page).getByRole('status')).toHaveText('Finished: you kept 2 of 3 stages');
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(steps(page).nth(0)).toContainText('Assistant: The clamp for the cable');
  await expect(steps(page).nth(1)).toContainText('Assistant: A thicker base');
});

test('a run that reaches its limit says which, and waits with what is built', async ({ page }) => {
  await openGearbox(page);
  await planned(page, PLAN, sets('base_t', '6 mm'), {
    pieces: ['The ribs.'],
    limit: { limit: 'run_cost', allowed: 6, used: 6.02 },
  });
  await plans(page).getByRole('button', { name: 'Approve and start' }).click();
  await expect(run(page).getByRole('status')).toHaveText('Reached a limit, and waits for you');
  await expect(run(page).getByRole('note')).toHaveText(/it has used the 6\.00 US dollars you gave it/);
  await expect(run(page).getByRole('button', { name: 'Go on' })).toBeEnabled();
  await expect(run(page).getByRole('button', { name: 'Accept 1 of 1' })).toBeEnabled();
});

test('a stage at its limit waits with what it built, and goes on before the stages that need it', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await planned(
    page,
    PLAN,
    { ...sets('base_t', '6 mm'), limit: { limit: 'repeated', allowed: 5, used: 5 } },
    sets('boss_d', '9 mm'),
  );
  await plans(page).getByRole('button', { name: 'Approve and start' }).click();
  await expect(run(page).getByRole('status')).toHaveText('Waits for your review');
  const stages = run(page).getByRole('list', { name: 'Stages' }).locator(':scope > li');
  await expect(stages.nth(0)).toHaveAttribute('data-state', 'paused');
  await expect(stages.nth(0)).toContainText('Begun, not finished: it reached a limit for one request');
  // The ribs stand on the base: they wait with it, and are not left out.
  await expect(stages.nth(1)).toHaveAttribute('data-state', 'waiting');
  await expect(stages.nth(2)).toHaveAttribute('data-state', 'built');
  const ticks = run(page).getByRole('checkbox');
  await expect(ticks).toHaveCount(2);
  await expect(ticks.nth(0)).not.toBeChecked();
  await expect(run(page).getByRole('button', { name: 'Accept 1 of 2' })).toBeEnabled();
  await expect(run(page)).toContainText('Go on finishes what was begun.');

  await script(page, sets('base_t', '7 mm'), sets('mount_h', '45 mm'));
  await run(page).getByRole('button', { name: 'Go on' }).click();
  await expect(run(page).getByRole('button', { name: 'Accept 3 of 3' })).toBeEnabled();
  await expect(assistant(page).getByRole('heading', { name: 'Stage 1 of 3, continued: A thicker base' })).toBeVisible();
  await expect(run(page).getByRole('button', { name: 'Go on' })).toHaveCount(0);
  expect(await sent(page, 'chat_go_on')).toEqual([{}]);
  expect(errors).toEqual([]);
});

test('a stage kept before it was finished still says so', async ({ page }) => {
  await openGearbox(page);
  await planned(page, PLAN, { ...sets('base_t', '6 mm'), stage: { state: 'paused', failure: 'cut_off' } }, sets('boss_d', '9 mm'));
  await plans(page).getByRole('button', { name: 'Approve and start' }).click();
  const stages = run(page).getByRole('list', { name: 'Stages' }).locator(':scope > li');
  await expect(stages.nth(0)).toContainText('Begun, not finished: the model’s reply was cut off');
  await run(page).getByRole('checkbox').nth(0).check();
  await run(page).getByRole('button', { name: 'Accept 2 of 2' }).click();
  await expect(run(page).getByRole('status')).toHaveText('Finished: you kept 2 of 3 stages');
  await expect(stages.nth(0)).toContainText('Kept as it was, not finished');
  await expect(stages.nth(1)).toHaveAttribute('data-state', 'left_out');
});

test('an answer the user types stays while the assistant goes on, and starts its stage in turn', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await planned(page, { ...PLAN, stages: [PLAN.stages[2], ...PLAN.stages.slice(0, 2)] }, {
    pieces: ['One thing first.'],
    stage: { state: 'asked', questions: [{ question: 'How thick is the cable?', default: '5 mm', options: [] }] },
  });
  const base = await heldReply(page, sets('base_t', '6 mm'));
  const ribs = await heldReply(page, sets('mount_h', '45 mm'));
  const clamp = await heldReply(page, sets('boss_d', '9 mm'));
  await plans(page).getByRole('button', { name: 'Approve and start' }).click();
  const cable = run(page).getByRole('textbox', { name: 'How thick is the cable?' });
  await cable.pressSequentially('7');
  await base();
  await expect(run(page).getByRole('status')).toHaveText('Stage 3 of 3');
  await expect(cable).toBeFocused();
  await cable.pressSequentially(' mm');
  await expect(cable).toHaveValue('7 mm');
  await cable.press('Enter');
  await expect(cable).toHaveCount(0);
  await expect(run(page).getByRole('status')).toHaveText('Stage 3 of 3');
  await ribs();
  await expect(run(page).getByRole('status')).toHaveText('Stage 1 of 3');
  expect(await sent(page, 'chat_run_answer')).toEqual([{ stage: 0, answers: ['7 mm'] }]);
  await clamp();
  await expect(run(page).getByRole('button', { name: 'Accept 3 of 3' })).toBeEnabled();
  expect(errors).toEqual([]);
});

test('a run waits again when its project opens again, unless the project has changed', async ({ page }) => {
  const { errors } = await openGearbox(page);
  const reopen = async () => {
    for (const name of ['hinges', 'gearbox']) {
      await page.evaluate((folder) => window.__acwMockCore!.invoke('project_open', { folder }), `/projects/${name}`);
      await expect(page.getByRole('banner')).toContainText(name);
    }
  };
  await planned(page, PLAN, sets('base_t', '6 mm'), sets('mount_h', '45 mm'), { pieces: ['The clamp '], end: 'hang' });
  await plans(page).getByRole('button', { name: 'Approve and start' }).click();
  await expect(run(page).getByRole('status')).toHaveText('Stage 3 of 3');
  await reopen();

  await expect(run(page).getByRole('status')).toHaveText('Interrupted, and waits for you');
  const stages = run(page).getByRole('list', { name: 'Stages' }).locator(':scope > li');
  for (const [n, state] of ['built', 'built', 'waiting'].entries()) await expect(stages.nth(n)).toHaveAttribute('data-state', state);
  await expect(stages.nth(0)).toContainText('Without it, these go too: Two ribs on the base');
  await expect(page.locator('canvas')).not.toHaveAttribute('data-ghost', '0');
  await expect(box(page)).toBeDisabled();
  const accept = run(page).getByRole('button', { name: 'Accept 2 of 2' });
  await expect(accept).toBeEnabled();
  // The core works out the card's changes and pictures once the project is open. The buttons stay in sight, and
  // not because this browser holds what it shows in its place: the app's own on Linux does not.
  const grow = () =>
    run(page).evaluate((card) => {
      card.closest('ol')!.style.overflowAnchor = 'none';
      const more = document.createElement('p');
      more.style.height = '2000px';
      card.prepend(more);
    });
  await grow();
  await expect(accept).toBeInViewport();
  // The user's place in the card is theirs once they did something in it.
  await run(page).getByRole('checkbox').nth(1).uncheck();
  await run(page).getByRole('checkbox').nth(1).check();
  await grow();
  await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  await expect(accept).not.toBeInViewport();
  await script(page, sets('boss_d', '9 mm'));
  await run(page).getByRole('button', { name: 'Go on' }).click();
  await expect(run(page).getByRole('status')).toHaveText('Waits for your review');
  await run(page).getByRole('checkbox').nth(1).uncheck();
  await run(page).getByRole('button', { name: 'Accept 2 of 3' }).click();
  await expect(run(page).getByRole('status')).toHaveText('Finished: you kept 2 of 3 stages');

  // The mock opens a project as it was first: without what was just accepted, so on another model.
  await planned(page, PLAN, sets('base_t', '7 mm'), { pieces: ['The ribs '], end: 'hang' });
  await plans(page).last().getByRole('button', { name: 'Approve and start' }).click();
  await expect(run(page).last().getByRole('status')).toHaveText('Stage 2 of 3');
  await reopen();
  await expect(run(page).last().getByRole('status')).toHaveText('Not kept: the project has changed since');
  await expect(run(page).last()).toContainText('Open the project with the files as they were');
  await expect(run(page).last().getByRole('button')).toHaveCount(0);
  await expect(box(page)).toBeEnabled();
  expect(errors).toEqual([]);
});

test('a program from outside cannot work alone, and the switch says why', async ({ page }) => {
  await openGearbox(page);
  await page.evaluate(async () => {
    const core = window.__acwMockCore;
    await core?.invoke('clients_set_on', { on: true });
    core?.connectProgram('Claude Code');
    core?.programBegins('Claude Code', 'Build a mount.');
  });
  const agent = page.getByRole('group', { name: 'How the assistant works' }).getByRole('button', { name: 'Agent' });
  await expect(agent).toHaveAttribute('aria-disabled', 'true');
  await expectReason(agent, /Only the app’s own assistant can do this/);
  await agent.click({ force: true });
  expect(await sent(page, 'chat_mode')).toEqual([]);
});
