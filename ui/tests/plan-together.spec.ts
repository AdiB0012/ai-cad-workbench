import { expect, test, type Page } from '@playwright/test';
import type { MockReply } from '../src/lib/core/mock';
import { open } from './app';

// Several planned parts built together (F-901, F-215): ticked on the Plan
// page, planned in a stage each, and what the project plan still asks about
// them answered once, in the run's card. The plan gets the answer with the
// stage that is kept.

const header = (page: Page) => page.getByRole('banner');
const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const box = (page: Page) => assistant(page).getByRole('textbox', { name: 'Message to the assistant' });
const plan = (page: Page) => page.getByRole('main', { name: 'Project plan', exact: true });
const planned = (page: Page) => plan(page).getByRole('region', { name: /^Planned/ });
const tick = (page: Page, part: string) => planned(page).getByRole('checkbox', { name: `Build ${part} together with others` });
const together = (page: Page) => plan(page).locator('[data-action="project.plan.together"]');
const question = (page: Page, id: string) => plan(page).getByRole('region', { name: 'Open questions' }).locator(`[data-question="${id}"]`);
const card = (page: Page) => assistant(page).getByRole('region', { name: 'Plan from the assistant' }).last();
const run = (page: Page) => assistant(page).getByRole('region', { name: 'The assistant works alone' });
const stages = (page: Page) => run(page).getByRole('list', { name: 'Stages' }).locator(':scope > li');
const tab = (page: Page, name: 'Plan' | 'Workspace') => page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name, exact: true });
const undo = (page: Page) => header(page).getByRole('button', { name: 'Undo' });

const call = (tool: string, input: unknown) => ({ id: 'call-1', tool, input, state: 'ok' as const, code: null, detail: null });
const makes = (part: string): MockReply => ({ pieces: ['Built.'], calls: [call('create_part', { part })] });

const script = (page: Page, ...replies: MockReply[]) =>
  page.evaluate((all) => all.forEach((reply) => window.__acwMockCore?.scriptReply(reply)), replies);

async function openCar(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/rc-f1'));
  await page.getByRole('complementary', { name: 'Project', exact: true }).getByRole('button', { name: 'Open project…' }).click();
  await expect(header(page)).toContainText('rc-f1');
  return opened;
}

const SIDEPODS = {
  summary: 'Both sidepods',
  steps: ['The left sidepod', 'The right one'],
  assertions: [{ id: 'wide', kind: 'size', part: 'sidepod_left', axis: 'X', min_mm: 1, max_mm: 200 }],
  stages: [
    { id: 'left', builds: 'The left sidepod', parts: ['sidepod_left'], call_count: 8 },
    { id: 'right', builds: 'The right sidepod', parts: ['sidepod_right'], call_count: 8 },
  ],
};

test('ticked parts are planned with a stage for each, and the answer to a plan question goes into the plan', async ({ page }) => {
  const { errors, outside } = await openCar(page);
  await expect(planned(page).getByRole('checkbox')).toHaveCount(5);
  await expect(plan(page).getByRole('checkbox')).toHaveCount(5);
  await expect(together(page)).toHaveText('Build together');
  await expect(together(page)).toBeDisabled();
  await expect(together(page)).toHaveAttribute('title', 'Tick at least two planned parts to have the assistant build them together.');

  // The right sidepod needs the left one first, so the two go together.
  await tick(page, 'Right sidepod').check();
  await expect(tick(page, 'Left sidepod')).toBeChecked();
  await expect(together(page)).toHaveText('Build 2 together');
  await tick(page, 'Left sidepod').uncheck();
  await expect(tick(page, 'Right sidepod')).not.toBeChecked();
  await tick(page, 'Left sidepod').check();
  await expect(together(page)).toBeDisabled();
  await tick(page, 'Right sidepod').check();
  // The card beside the tick still opens the entry, and the tick is not lost with it.
  await planned(page).getByRole('button', { name: 'Nose cone' }).click();
  await expect(plan(page).getByRole('heading', { name: /^Parts and tasks/ })).toBeVisible();
  await plan(page).getByRole('button', { name: 'Done', exact: true }).click();
  await together(page).click();

  // The request is the user's to read and send, on Agent.
  await expect(box(page)).toBeFocused();
  await expect(box(page)).toHaveValue('Build these parts from the project plan, each as a stage of its own: Left sidepod (id sidepod_left), Right sidepod (id sidepod_right).');
  const ways = assistant(page).getByRole('group', { name: 'How the assistant works' });
  await expect(ways.getByRole('button', { pressed: true })).toHaveText('Agent');
  await expect(planned(page).getByRole('checkbox', { checked: true })).toHaveCount(0);

  await script(page, { pieces: ['Here is the plan.'], calls: [call('submit_plan', SIDEPODS)] }, makes('sidepod_left'), makes('sidepod_right'));
  await box(page).press('Enter');
  await expect(card(page)).toHaveAttribute('data-state', 'proposed');
  await expect(card(page).getByRole('list', { name: 'Stages' }).getByRole('listitem')).toHaveText([/The left sidepod/, /The right sidepod/]);
  await card(page).getByRole('button', { name: 'Approve and start' }).click();

  // The plan's question about both is asked once, and holds both.
  await expect(run(page).getByRole('status')).toHaveText('Waits for your answer');
  await expect(stages(page).nth(0)).toHaveAttribute('data-state', 'asked');
  await expect(stages(page).nth(1)).toHaveAttribute('data-state', 'waiting');
  const asked = run(page).getByRole('group', { name: 'Questions about: The left sidepod' });
  await expect(asked).toContainText('Battery: 2S 4000 or 5000 mAh?');
  await expect(asked).toContainText('The project plan asks this too. It gets your answer with the stage you keep.');
  const answer = asked.getByRole('textbox');
  await expect(answer).toHaveCount(1);
  await expect(answer).toHaveAttribute('maxlength', '500');
  await answer.fill('4000 mAh');
  await asked.getByRole('button', { name: 'Send answers' }).click();
  await expect(run(page).getByRole('checkbox')).toHaveCount(2);
  // Nothing is in the plan before the user's word.
  await tab(page, 'Plan').click();
  await expect(question(page, 'battery')).toBeVisible();
  await tab(page, 'Workspace').click();

  // The stage that asked goes. The other one was built with the answer too.
  await run(page).getByRole('checkbox').nth(0).uncheck();
  await run(page).getByRole('button', { name: 'Accept 1 of 2' }).click();
  await expect(run(page).getByRole('status')).toHaveText('Finished: you kept 1 of 2 stages');
  await tab(page, 'Plan').click();
  await expect(question(page, 'battery')).toHaveCount(0);
  await expect(question(page, 'nose')).toBeVisible();
  await expect(plan(page)).toContainText('2 more are answered.');
  const made = () => page.evaluate(async () => (await window.__acwMockCore!.invoke('project_snapshot')).slices.parts.map((part) => part.id).filter((id) => id.startsWith('sidepod')));
  expect(await made()).toEqual(['sidepod_right']);

  // One undo takes back both.
  await undo(page).click();
  await expect(question(page, 'battery')).toBeVisible();
  expect(await made()).toEqual([]);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a run that is rejected leaves the question of the plan open', async ({ page }) => {
  await openCar(page);
  await script(page, { pieces: ['Here is the plan.'], calls: [call('submit_plan', SIDEPODS)] }, makes('sidepod_left'), makes('sidepod_right'));
  await tick(page, 'Right sidepod').check();
  await together(page).click();
  await box(page).press('Enter');
  await card(page).getByRole('button', { name: 'Approve and start' }).click();
  await run(page).getByRole('button', { name: 'Use the proposals' }).click();
  await expect(run(page).getByRole('checkbox')).toHaveCount(2);
  await run(page).getByRole('button', { name: 'Reject all' }).click();
  await expect(run(page).getByRole('status')).toHaveText('Finished: you kept 0 of 2 stages');
  await tab(page, 'Plan').click();
  await expect(question(page, 'battery')).toBeVisible();
});

test('a plan with one part to build has no ticks', async ({ page }) => {
  await openCar(page);
  await page.evaluate(async () => {
    const core = window.__acwMockCore!;
    const { slices } = await core.invoke('project_snapshot');
    await core.invoke('edit_call', { tool: 'set_project_plan', input: { items: [{ id: 'nose_cone' }, { id: 'servo_tray' }] }, label: 'Plan', based_on: slices.project!.revision });
  });
  await expect(planned(page).getByRole('listitem')).toHaveCount(1);
  await expect(plan(page).getByRole('checkbox')).toHaveCount(0);
  await expect(together(page)).toHaveCount(0);
});
