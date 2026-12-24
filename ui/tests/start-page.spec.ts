import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// The start page of a project (F-901): a project with a plan opens with it.
// It shows how far the parts are, what to do next and for which part, the
// open questions and every part by its status, and what the assistant cost
// this month (F-305). Each click leads to where the work is. The plan itself
// and its edits are in project-plan.spec.ts.

const header = (page: Page) => page.getByRole('banner');
const status = (page: Page) => page.getByRole('contentinfo', { name: 'Status' });
const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const checks = (page: Page) => page.getByRole('region', { name: 'Checks and history' });
const box = (page: Page) => assistant(page).getByRole('textbox', { name: 'Message to the assistant' });
const tabs = (page: Page) => page.getByRole('navigation', { name: 'Mode' });
const tab = (page: Page, name: string) => tabs(page).getByRole('button', { name, exact: true });
const plan = (page: Page) => page.getByRole('main', { name: 'Project plan', exact: true });
const next = (page: Page) => plan(page).getByRole('region', { name: 'Next step' });
const heading = (page: Page) => plan(page).getByTestId('plan-next');
const later = (page: Page) => next(page).getByRole('list', { name: 'What comes then' }).getByRole('listitem');
const questions = (page: Page) => plan(page).getByRole('region', { name: 'Open questions' });
const question = (page: Page, id: string) => questions(page).locator(`[data-question="${id}"]`);
const bar = (page: Page) => plan(page).getByRole('progressbar');
const card = (page: Page, part: string) => plan(page).locator(`[data-part="${part}"]`);
const undo = (page: Page) => header(page).getByRole('button', { name: 'Undo' });
const selected = (page: Page) => header(page).getByTestId('selected-part');

async function openProject(page: Page, name: string) {
  const opened = await open(page);
  await page.evaluate((n) => window.__acwMockCore?.pickFolder(`/projects/${n}`), name);
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(header(page)).toContainText(name);
  return opened;
}

/** The parts of each column, by their ids. */
const board = (page: Page) =>
  plan(page)
    .locator('[data-column]')
    .evaluateAll((columns) =>
      Object.fromEntries(columns.map((c) => [c.getAttribute('data-column'), [...c.querySelectorAll('[data-part]')].map((part) => part.getAttribute('data-part'))])),
    );

/** Where each part of the project stands, as the core says it. */
const inCore = (page: Page) =>
  page.evaluate(async () => {
    const { slices } = await window.__acwMockCore!.invoke('project_snapshot');
    return Object.fromEntries(slices.parts.map((part) => [part.id, part.lifecycle.status]));
  });

/** Changes the thickness of `part` by hand, which makes another version of it. */
const thicken = (page: Page, part: string, distance_mm: number, label: string) =>
  page.evaluate(
    async ([part, distance_mm, label]) => {
      const { slices } = await window.__acwMockCore!.invoke('project_snapshot');
      return window.__acwMockCore!.invoke('edit_call', { tool: 'set_feature', input: { part, id: 'body', set: { distance_mm } }, label, based_on: slices.project!.revision });
    },
    [part, distance_mm, label] as const,
  );

const CAR = {
  planned: ['nose_cone', 'rear_wing', 'diffuser', 'sidepod_left', 'sidepod_right'],
  modeled: ['motor_mount', 'front_wing'],
  checked: ['rear_axle_carrier', 'steering_rack_mount', 'engine_cover'],
  print_ready: ['gear_cover', 'servo_tray'],
  printed: ['receiver_box'],
  fit_confirmed: ['chassis_tub', 'front_axle_carrier', 'battery_strap'],
};

for (const colorScheme of ['light', 'dark'] as const) {
  test(`a project with a plan opens with it: progress, the next step, questions and every part by status, in the ${colorScheme} theme`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme });
    const { errors, outside } = await openProject(page, 'rc-f1');
    await expect(plan(page).getByRole('heading', { level: 1 })).toHaveText('rc-f1');
    await expect(plan(page)).toContainText('16 parts · 1 of 3 tasks done · Bambu Lab P1S · PLA');
    await expect(tab(page, 'Plan')).toHaveAttribute('aria-pressed', 'true');

    // How far it is.
    await expect(bar(page)).toHaveAttribute('aria-valuenow', '3');
    await expect(bar(page)).toHaveAttribute('aria-valuemax', '16');
    const progress = plan(page).getByRole('region', { name: 'Progress' });
    await expect(progress).toContainText('3 of 16 parts fit confirmed');
    await expect(progress).toContainText('19 %');
    await expect(progress).toContainText('5 planned · 2 modeled · 3 checked · 2 print-ready · 1 printed');

    // What to do, for which part, and what comes then.
    await expect(heading(page)).toHaveText('Report how Receiver box fitted');
    await expect(next(page).getByRole('button', { name: 'Report the fit' })).toBeEnabled();
    await expect(later(page)).toHaveText([/^Then\s+Fix Motor mount: Overhang 62°\s+Show the finding$/, /^After that\s+Agree on the body loft\s+Mark as done$/]);

    // What is open, each with its proposal and what waits for it.
    await expect(questions(page).locator('[data-question]')).toHaveCount(3);
    await expect(question(page, 'nose')).toContainText('Proposed: 3 pieces: the longest one is 248 mm, and the plate takes 256 mm');
    await expect(question(page, 'nose')).toContainText('Holds up: Nose cone');
    await expect(questions(page)).toContainText('1 more is answered.');

    // Every part once, in the column of the status that the core gives it.
    expect(await board(page)).toEqual(CAR);
    for (const [part, at] of Object.entries(await inCore(page))) expect(CAR[at]).toContain(part);
    await expect(card(page, 'nose_cone')).toContainText('Split the nose in 3 or 4 pieces?');
    await expect(card(page, 'rear_axle_carrier')).toContainText('Reprint needed');
    await expect(status(page)).toContainText(/This month: \$\d+\.\d\d on cloud models/);

    // The workspace is out of sight and out of reach.
    await expect(project(page)).toBeHidden();
    await expect(checks(page)).toBeHidden();
    await expect(assistant(page)).toBeHidden();
    await info.attach(`start page, ${colorScheme}`, { body: await page.screenshot(), contentType: 'image/png' });
    expect(errors).toEqual([]);
    expect(outside).toEqual([]);
  });
}

test('an edit after the print puts a part under reprint on the page and in Print prep, and undo takes it off (AC-20)', async ({ page }) => {
  const { errors } = await openProject(page, 'rc-f1');
  await expect(card(page, 'chassis_tub')).toContainText('Printed Dec 22, 2026');
  const revised = await thicken(page, 'chassis_tub', 9, 'Thicker <b>floor</b>');
  expect(revised).toMatchObject({ result: { ok: true } });

  // The true status: checked again, and its print is outdated.
  await expect.poll(async () => (await board(page)).checked).toContain('chassis_tub');
  await expect(card(page, 'chassis_tub')).toContainText('Reprint needed');
  await expect(bar(page)).toHaveAttribute('aria-valuenow', '2');
  expect((await inCore(page)).chassis_tub).toBe('checked');
  await tab(page, 'Workspace').click();
  await tab(page, 'Print prep').click();
  const reprint = project(page).getByRole('region', { name: 'Reprint' });
  await expect(reprint).toContainText('Chassis tub');
  await expect(reprint).toContainText('Changed since the print: Thicker <b>floor</b>');
  await expect(reprint).toContainText('Rear axle carrier');

  await tab(page, 'Plan').click();
  await undo(page).click();
  await expect.poll(() => board(page)).toEqual(CAR);
  await expect(card(page, 'chassis_tub')).toContainText('Printed Dec 22, 2026');
  await tab(page, 'Workspace').click();
  await expect(reprint).not.toContainText('Chassis tub');
  expect(errors).toEqual([]);
});

test('each step starts where its work is', async ({ page }) => {
  const { errors } = await openProject(page, 'rc-f1');
  // The fit of a print is reported in Print prep.
  await next(page).getByRole('button', { name: 'Report the fit' }).click();
  await expect(plan(page)).toHaveCount(0);
  await expect(tab(page, 'Print prep')).toHaveAttribute('aria-pressed', 'true');
  await expect(selected(page)).toContainText('Receiver box');
  await expect(assistant(page)).toContainText('Did it fit?');

  // A finding is a row of the Checks tab.
  await tab(page, 'Plan').click();
  await later(page).nth(0).getByRole('button', { name: 'Show the finding' }).click();
  await expect(plan(page)).toHaveCount(0);
  await expect(selected(page)).toContainText('Motor mount');
  await expect(checks(page).getByRole('button', { name: 'Fix…' }).first()).toBeInViewport();

  // A task is done here, and what waited for it can be built.
  await tab(page, 'Plan').click();
  await later(page).nth(1).getByRole('button', { name: 'Mark as done' }).click();
  await expect(plan(page)).toContainText('2 of 3 tasks done');
  await expect(card(page, 'rear_wing')).not.toContainText('Waits');
  await expect(later(page).nth(1)).toContainText('Fix Front wing: Overhang 62°');

  // A part shows in the workspace; a planned one opens in the plan, with the focus on it.
  await card(page, 'diffuser').getByRole('button').click();
  const entry = plan(page).locator('[data-entry="diffuser"]');
  await expect(entry.getByRole('button', { name: 'Build by hand' })).toBeVisible();
  await expect(entry.getByRole('button').first()).toBeFocused();
  await plan(page).getByRole('button', { name: 'Done', exact: true }).click();
  await expect(plan(page).getByRole('button', { name: 'Edit plan' })).toBeFocused();
  await card(page, 'engine_cover').getByRole('button').click();
  await expect(plan(page)).toHaveCount(0);
  await expect(selected(page)).toContainText('Engine cover');
  expect(errors).toEqual([]);
});

test('a question is answered in place, with the proposal or with an answer of the user', async ({ page }) => {
  const { errors } = await openProject(page, 'rc-f1');
  await question(page, 'nose').getByRole('button', { name: 'Use proposal' }).click();
  await expect(question(page, 'nose')).toHaveCount(0);
  await expect(questions(page)).toContainText('2 more are answered.');
  await expect(card(page, 'nose_cone')).not.toContainText('Split');

  const battery = question(page, 'battery');
  const other = battery.getByRole('button', { name: 'Other answer' });
  const field = battery.getByRole('textbox', { name: 'Your answer to: Battery: 2S 4000 or 5000 mAh?' });
  await other.click();
  await expect(field).toBeFocused();
  await expect(battery.getByRole('button', { name: 'Answer', exact: true })).toBeDisabled();
  // Escape puts the field away and keeps nothing.
  await field.fill('4000');
  await field.press('Escape');
  await expect(field).toHaveCount(0);
  await expect(other).toBeFocused();
  await other.click();
  await expect(field).toHaveValue('');
  await field.fill('  3S 4000 mAh ');
  await field.press('Enter');
  await expect(battery).toHaveCount(0);
  const answers = await page.evaluate(async () => {
    const { slices } = await window.__acwMockCore!.invoke('project_snapshot');
    return Object.fromEntries(slices.plan.questions.map((q) => [q.id, q.answer]));
  });
  expect(answers).toEqual({
    nose: '3 pieces: the longest one is 248 mm, and the plate takes 256 mm',
    servo: 'The Hitec HS-422',
    battery: '3S 4000 mAh',
    tyres: null,
  });
  await question(page, 'tyres').getByRole('button', { name: 'Use proposal' }).click();
  await expect(questions(page)).toContainText('No question is open.');
  // Each answer was one step of undo.
  for (let i = 0; i < 3; i += 1) await undo(page).click();
  await expect(questions(page).locator('[data-question]')).toHaveCount(3);
  expect(errors).toEqual([]);
});

test('the assistant works beside the plan, and what waits for the user says where', async ({ page }) => {
  const { errors } = await openProject(page, 'rc-f1');
  const beside = header(page).getByRole('button', { name: 'Show or hide the assistant' });
  await expect(beside).toHaveAttribute('aria-pressed', 'false');
  await beside.click();
  await expect(box(page)).toBeVisible();
  // Nothing of the page is under it.
  const [left, right] = [(await plan(page).boundingBox())!, (await assistant(page).boundingBox())!];
  expect(left.x + left.width).toBeLessThanOrEqual(right.x + 0.5);

  // A part is built with it: the request is written, and the user sends it.
  await card(page, 'nose_cone').getByRole('button').click();
  await plan(page).getByRole('button', { name: 'Build with the assistant' }).click();
  await expect(box(page)).toHaveValue('Build the part Nose cone (id nose_cone) from the project plan.');
  // The tab that is open leaves it all as it is.
  await tab(page, 'Plan').click();
  await expect(box(page)).toBeVisible();
  await plan(page).getByRole('button', { name: 'Done', exact: true }).click();

  // A plan it proposed waits beside the page, and the page says so.
  await page.evaluate(() =>
    window.__acwMockCore?.scriptReply({
      pieces: ['A halo is missing.'],
      calls: [{ id: 'plan', tool: 'propose_project_plan', state: 'ok', detail: null, code: null, input: { items: [{ id: 'halo' }] } }],
    }),
  );
  await box(page).fill('What is missing?');
  await box(page).press('Enter');
  await expect(plan(page).getByRole('status').filter({ hasText: 'Accept or decline it' })).toBeVisible();
  await expect(question(page, 'nose').getByRole('button', { name: 'Use proposal' })).toBeDisabled();
  await beside.click();
  await plan(page).getByRole('button', { name: 'Show the assistant' }).click();
  await assistant(page).getByRole('button', { name: 'Decline' }).click();
  await expect(question(page, 'nose').getByRole('button', { name: 'Use proposal' })).toBeEnabled();
  // The conversation goes on in the workspace.
  await next(page).getByRole('button', { name: 'Continue the conversation' }).click();
  await expect(plan(page)).toHaveCount(0);
  await expect(assistant(page)).toContainText('A halo is missing.');
  await expect(box(page)).toBeVisible();
  expect(errors).toEqual([]);
});

test('what the palette runs over the plan shows where it acts (NF-20)', async ({ page }) => {
  const { errors } = await openProject(page, 'rc-f1');
  const run = async (title: string) => {
    await page.keyboard.press('Control+k');
    await page.getByRole('combobox', { name: 'Command palette' }).fill(title);
    await page.getByRole('option', { name: title, exact: true }).click();
  };
  // The assistant's own menus stand beside the plan.
  await run("Show what the assistant's replies cost");
  await expect(assistant(page).getByRole('dialog')).toBeVisible();
  await expect(plan(page)).toBeVisible();
  await page.keyboard.press('Escape');

  // The form that accepts a warning is in the Checks tab.
  await page.keyboard.press('Control+k');
  await page.getByRole('combobox', { name: 'Command palette' }).fill('checks.accept.front_wing');
  await page.locator('[data-action-id="checks.accept.front_wing.overhang"]').click();
  await expect(plan(page)).toHaveCount(0);
  await expect(checks(page).getByRole('textbox')).toBeFocused();
  await page.keyboard.press('Escape');

  // The parts come apart in Assemble mode.
  await tab(page, 'Plan').click();
  await page.keyboard.press('Control+k');
  await page.getByRole('combobox', { name: 'Command palette' }).fill('layout.explode');
  await page.locator('[data-action-id="layout.explode"]').click();
  await expect(plan(page)).toHaveCount(0);
  await expect(tab(page, 'Assemble')).toHaveAttribute('aria-pressed', 'true');
  expect(errors).toEqual([]);
});

test('fixes that wait over the model are named on the page, with the way back', async ({ page }) => {
  const { errors } = await openProject(page, 'rc-f1');
  await later(page).nth(0).getByRole('button', { name: 'Show the finding' }).click();
  await checks(page).getByRole('button', { name: 'Fix…' }).first().click();
  const fixes = page.getByRole('region', { name: 'Fixes for a print check' });
  await expect(fixes).toBeVisible();
  await tab(page, 'Plan').click();
  await expect(fixes).toBeHidden();
  const waits = plan(page).getByRole('status').filter({ hasText: 'Fixes are open in the workspace' });
  await waits.getByRole('button', { name: 'Go to the fixes' }).click();
  await expect(plan(page)).toHaveCount(0);
  await expect(fixes).toBeVisible();
  expect(errors).toEqual([]);
});

test('the first-run guide is never behind the plan', async ({ page }) => {
  const { errors } = await openProject(page, 'rc-f1');
  const guide = page.getByRole('region', { name: 'Getting started' });
  await page.keyboard.press('Control+,');
  await page.getByRole('dialog', { name: 'Settings' }).getByRole('button', { name: 'Getting started' }).click();
  await expect(guide).toBeVisible();
  await expect(plan(page)).toHaveCount(0);
  // A project with a plan that opens meanwhile leaves it in view.
  await page.evaluate(() => window.__acwMockCore!.invoke('project_open', { folder: '/projects/planned-car' }));
  await expect(header(page)).toContainText('planned-car');
  await expect(guide).toBeVisible();
  // Behind the plan the user turned to, it is found again.
  await tab(page, 'Plan').click();
  await expect(guide).toBeHidden();
  await page.keyboard.press('Control+,');
  await page.getByRole('dialog', { name: 'Settings' }).getByRole('button', { name: 'Getting started' }).click();
  await expect(guide).toBeVisible();
  expect(errors).toEqual([]);
});

test('names, notes and questions of a plan show as text, however long they are', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 700 });
  const { errors, outside } = await openProject(page, 'gearbox');
  const long = 'Unterbodenverstrebungshalterung'.repeat(4).slice(0, 60);
  const input = {
    items: [
      { id: 'halo', name: '<img src=x onerror=alert(1)>', task: true, note: '<b>First</b> of all' },
      { id: 'long', name: long, note: 'x'.repeat(400) },
      { id: 'wing', needs: ['halo'] },
    ],
    questions: [{ id: 'q', question: `<i>${'Wie'.repeat(60)}</i>`, proposal: 'y'.repeat(300), blocks: ['wing'] }],
  };
  await page.evaluate(async (input) => {
    const { slices } = await window.__acwMockCore!.invoke('project_snapshot');
    await window.__acwMockCore!.invoke('edit_call', { tool: 'set_project_plan', input, label: 'Plan', based_on: slices.project!.revision });
  }, input);
  await tab(page, 'Plan').click();
  await expect(heading(page)).toHaveText('<img src=x onerror=alert(1)>');
  await expect(next(page)).toContainText('<b>First</b> of all');
  await expect(plan(page).locator('img, i, b')).toHaveCount(0);
  await expect(card(page, 'long')).toContainText(long);
  // Nothing sticks out to the side, with the assistant beside it neither.
  const over = () => plan(page).evaluate((el) => [el, ...el.querySelectorAll<HTMLElement>('*')].filter((e) => e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).display !== 'inline').map((e) => e.className));
  expect(await over()).toEqual([]);
  await header(page).getByRole('button', { name: 'Show or hide the assistant' }).click();
  await expect(assistant(page)).toBeVisible();
  expect(await over()).toEqual([]);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});
