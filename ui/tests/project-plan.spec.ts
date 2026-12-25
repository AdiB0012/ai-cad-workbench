import { expect, test, type Page } from '@playwright/test';
import { called, open, undone } from './app';

// The project plan (F-901, UC-10): the card of a plan the assistant
// proposed, of which nothing is kept before the user accepts it; the plan
// with its order, its questions and what comes next; the edits by hand, each
// one step of undo; and the two ways to start an entry. What the page shows
// when it opens is in start-page.spec.ts.

const header = (page: Page) => page.getByRole('banner');
const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const box = (page: Page) => assistant(page).getByRole('textbox', { name: 'Message to the assistant' });
const tab = (page: Page, name: 'Plan' | 'Workspace') => page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name, exact: true });
const plan = (page: Page) => page.getByRole('main', { name: 'Project plan', exact: true });
const card = (page: Page) => assistant(page).getByRole('region', { name: 'Project plan from the assistant' });
const undo = (page: Page) => header(page).getByRole('button', { name: 'Undo' });
const entry = (where: ReturnType<typeof plan>, id: string) => where.locator(`[data-entry="${id}"]`);
const question = (where: ReturnType<typeof plan>, id: string) => where.locator(`[data-question="${id}"]`);
const next = (page: Page) => plan(page).getByTestId('plan-next');
/** What comes after the first entry: by its id. */
const later = (page: Page, id: string) => plan(page).locator(`[data-later="${id}"]`);
const column = (page: Page, name: string) => plan(page).getByRole('region', { name: new RegExp(`^${name} `) });
/** The entries of the plan or a card, in their order, by their ids. */
const order = (where: ReturnType<typeof plan>) => where.locator('[data-entry]').evaluateAll((rows) => rows.map((row) => row.getAttribute('data-entry')));

async function openProject(page: Page, name: string) {
  const opened = await open(page);
  await page.evaluate((n) => window.__acwMockCore?.pickFolder(`/projects/${n}`), name);
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(header(page)).toContainText(name);
  return opened;
}

/** Opens the project whose plan names nine parts and tasks, which shows its plan. */
async function openPlan(page: Page) {
  const opened = await openProject(page, 'planned-car');
  await expect(plan(page)).toBeVisible();
  return opened;
}

/** Shows the plan's entries and questions, to be edited. */
async function edit(page: Page) {
  await plan(page).getByRole('button', { name: 'Edit plan' }).click();
  await expect(plan(page).getByRole('heading', { name: 'Parts and tasks' })).toBeVisible();
}

const overview = (page: Page) => plan(page).getByRole('button', { name: 'Done', exact: true }).click();

/** Shows the assistant beside the plan. */
const besideIt = (page: Page) => header(page).getByRole('button', { name: 'Show or hide the assistant' }).click();

/** The plan as the core has it, and how often it changed. */
const inCore = (page: Page) =>
  page.evaluate(async () => {
    const { slices } = await window.__acwMockCore!.invoke('project_snapshot');
    return { items: slices.plan.items, questions: slices.plan.questions, revision: slices.project?.revision };
  });

const sent = (page: Page, command: string) =>
  page.evaluate((wanted) => window.__acwMockCore?.calls.filter((c) => c.command === wanted).map((c) => c.args) ?? [], command);

const CAR = {
  items: [
    { id: 'fit_coupon', name: 'Print the fit coupon', task: true },
    { id: 'chassis_floor', note: 'Two pieces: longer than the printer' },
    { id: 'motor_mount', needs: ['chassis_floor', 'fit_coupon'] },
    { id: 'rear_wing', needs: ['motor_mount'] },
  ],
  questions: [{ id: 'motor', question: 'Which motor drives the rear axle?', proposal: 'A 3650 brushless motor', blocks: ['motor_mount'] }],
};

/** Sends `text`, which the model answers with `input` as its proposal. */
async function propose(page: Page, input: unknown, text = 'A 1:7 F1 car with a rear motor.') {
  await page.evaluate(
    (proposed) =>
      window.__acwMockCore?.scriptReply({
        pieces: ['Here is a plan.'],
        calls: [{ id: 'plan', tool: 'propose_project_plan', state: 'ok', detail: null, code: null, input: proposed }],
      }),
    input,
  );
  await box(page).fill(text);
  await box(page).press('Enter');
  await expect(card(page).last()).toHaveAttribute('data-state', 'proposed');
}

for (const colorScheme of ['light', 'dark'] as const) {
  test(`a proposed plan is edited in its card, and nothing is kept before Accept, in the ${colorScheme} theme`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme });
    const { errors, outside } = await openProject(page, 'gearbox');
    const before = await inCore(page);
    expect(before.items).toEqual([]);
    await propose(page, CAR);
    expect(await order(card(page))).toEqual(['fit_coupon', 'chassis_floor', 'motor_mount', 'rear_wing']);
    // It is the first plan: everything in it is new, so nothing says so.
    await expect(card(page).locator('[data-mark]')).toHaveCount(0);

    // Its answer, another order, a part more and one less: all in the card.
    await question(card(page), 'motor').getByRole('button', { name: 'Use proposal' }).click();
    await expect(question(card(page), 'motor')).toHaveAttribute('data-open', 'false');
    await card(page).getByRole('button', { name: 'Rear wing' }).click();
    await card(page).getByRole('button', { name: 'Remove from the plan' }).click();
    await card(page).getByRole('textbox', { name: 'Name of a part or task' }).fill('Nose cone');
    await card(page).getByRole('button', { name: 'Add', exact: true }).click();
    await card(page).getByRole('button', { name: 'Nose cone' }).click();
    await card(page).getByRole('button', { name: 'Move up' }).click();
    const edited = ['fit_coupon', 'chassis_floor', 'nose_cone', 'motor_mount'];
    await expect.poll(() => order(card(page))).toEqual(edited);
    await info.attach(`proposal, ${colorScheme}`, { body: await page.screenshot(), contentType: 'image/png' });
    expect(await inCore(page)).toEqual(before);

    await card(page).getByRole('button', { name: 'Accept the plan' }).click();
    await expect(card(page)).toHaveAttribute('data-state', 'accepted');
    await expect(card(page)).toContainText('You edited it before accepting it.');
    // The plan opens with what was accepted, beside the conversation: a planned part each, in one undo step.
    await expect(column(page, 'Planned')).toContainText('Chassis floor');
    await expect(column(page, 'Checked')).toContainText('Motor mount');
    await expect(card(page)).toBeVisible();
    await edit(page);
    expect(await order(plan(page))).toEqual(edited);
    await expect(entry(plan(page), 'chassis_floor')).toContainText('Planned');
    await expect(entry(plan(page), 'motor_mount')).toContainText('Checked');
    await undo(page).click();
    await expect(plan(page).locator('[data-entry]')).toHaveCount(0);
    expect((await inCore(page)).items).toEqual([]);
    await tab(page, 'Workspace').click();
    await page.getByRole('tab', { name: 'History' }).click();
    await expect(undone(page)).toHaveText(['Project plan from the assistant']);
    expect(errors).toEqual([]);
    expect(outside).toEqual([]);
  });
}

test('an answer that still stands in its field counts when the plan is accepted', async ({ page }) => {
  const { errors } = await openProject(page, 'gearbox');
  await propose(page, { ...CAR, questions: [...CAR.questions, { id: 'battery', question: 'Which battery?', proposal: 'A 2S pack' }] });
  await question(card(page), 'motor').getByRole('textbox').fill(' A 2212 outrunner ');
  await card(page).getByRole('button', { name: 'Accept the plan' }).click();
  await expect(card(page)).toContainText('You edited it before accepting it.');
  await edit(page);
  await expect(question(plan(page), 'motor')).toHaveAttribute('data-open', 'false');
  await expect(question(plan(page), 'motor')).toContainText('A 2212 outrunner');
  await expect(question(plan(page), 'battery')).toHaveAttribute('data-open', 'true');
  expect(errors).toEqual([]);
});

test('a declined proposal and one the user talks past keep nothing', async ({ page }) => {
  const { errors } = await openPlan(page);
  const before = await inCore(page);
  await besideIt(page);
  await propose(page, { items: [{ id: 'halo' }] });
  await card(page).getByRole('button', { name: 'Decline' }).click();
  await expect(card(page)).toHaveAttribute('data-state', 'declined');
  await propose(page, { items: [{ id: 'cockpit' }] });
  await box(page).fill('Wait, why a cockpit?');
  await box(page).press('Enter');
  await expect(card(page).last()).toHaveAttribute('data-state', 'set_aside');
  await expect(card(page).getByRole('button')).toHaveCount(0);
  expect(await inCore(page)).toEqual(before);
  expect(errors).toEqual([]);
});

test('a proposed change says what it does to the plan, which waits meanwhile', async ({ page }) => {
  const { errors } = await openPlan(page);
  await besideIt(page);
  await edit(page);
  await propose(
    page,
    {
      items: [{ id: 'battery_tray', needs: ['chassis'], after: 'motor_mount' }, { id: 'nose', note: 'Soft tip' }],
      questions: [{ id: 'motor', question: 'Which motor drives the rear axle?', proposal: 'A 3650', answer: 'A 2212' }],
      remove: ['first_drive'],
    },
    'The motor is a 2212. Add a battery tray.',
  );
  const mark = (id: string) => entry(card(page), id).locator('[data-mark]');
  await expect(mark('battery_tray')).toHaveText('New');
  await expect(mark('nose')).toHaveText('Changed');
  await expect(mark('chassis')).toHaveCount(0);
  await expect(question(card(page), 'motor').locator('[data-mark]')).toHaveText('Changed');
  await expect(card(page)).toContainText('Takes out: First drive');
  // The plan beside it cannot be edited until the user has decided.
  await expect(plan(page)).toContainText('Accept or decline it in the assistant panel first.');
  await expect(plan(page).getByRole('textbox', { name: 'Name of a part or task' })).toBeDisabled();
  await expect(question(plan(page), 'motor').getByRole('button', { name: 'Use proposal' })).toBeDisabled();

  await card(page).getByRole('button', { name: 'Accept the plan' }).click();
  await expect(entry(plan(page), 'battery_tray')).toBeVisible();
  expect(await order(plan(page))).toEqual([
    'fit_coupon', 'chassis', 'motor_mount', 'battery_tray', 'servo_mount', 'nose', 'front_wing', 'rear_wing', 'body_shell',
  ]);
  await expect(entry(plan(page), 'motor_mount')).not.toContainText('Waits');
  expect(errors).toEqual([]);
});

for (const [colorScheme, locale] of [
  ['light', 'en'],
  ['dark', 'de'],
] as const) {
  test(`the plan names what comes next and what the rest waits for, in the ${colorScheme} theme (${locale})`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme });
    const { errors } = await openPlan(page);
    await expect(next(page)).toHaveAttribute('data-entry', 'chassis');
    await expect(later(page, 'servo_mount')).toContainText('Build Steering servo mount');
    await expect(later(page, 'front_wing')).toContainText('Build Front wing');
    await edit(page);
    await expect(entry(plan(page), 'motor_mount')).toContainText('Waits for an answer: Which motor drives the rear axle?');
    await expect(entry(plan(page), 'rear_wing')).toContainText('Waits for: Motor mount');
    await expect(entry(plan(page), 'nose')).toContainText('Checked');
    // A part the plan does not name, and the way to put it in.
    await expect(plan(page)).toContainText('Not in the plan: Wheel');
    await plan(page).getByRole('button', { name: 'Add to the plan' }).click();
    await expect(entry(plan(page), 'wheel')).toContainText('Checked');
    await expect(plan(page)).not.toContainText('Not in the plan');

    // An answer of the user's own frees what waited for it.
    const motor = question(plan(page), 'motor');
    await motor.getByRole('textbox').fill('A 2212 outrunner');
    await motor.getByRole('textbox').press('Enter');
    await expect(motor).toContainText('A 2212 outrunner');
    await expect(entry(plan(page), 'motor_mount')).not.toContainText('Waits');
    await overview(page);
    await expect(later(page, 'motor_mount')).toContainText('Build Motor mount');
    await edit(page);
    // It can be changed, starting from what it was.
    await question(plan(page), 'motor').getByRole('button', { name: 'Change the answer' }).click();
    await expect(question(plan(page), 'motor').getByRole('textbox')).toHaveValue('A 2212 outrunner');
    await expect(entry(plan(page), 'motor_mount')).toContainText('Waits for an answer');
    if (locale === 'de') {
      await header(page).getByRole('button', { name: 'Settings' }).click();
      await page.getByRole('dialog', { name: 'Settings' }).getByRole('button', { name: 'Deutsch' }).click();
      await page.keyboard.press('Escape');
      await expect(page.getByRole('main', { name: 'Projektplan' })).toContainText('Teile und Aufgaben');
    }
    await info.attach(`plan, ${colorScheme}, ${locale}`, { body: await page.screenshot(), contentType: 'image/png' });
    expect(errors).toEqual([]);
  });
}

test('entries are added, moved, renamed and removed by hand, each as one undo step', async ({ page }) => {
  const { errors } = await openPlan(page);
  await edit(page);
  const typed = plan(page).getByRole('textbox', { name: 'Name of a part or task' });
  const add = plan(page).getByRole('button', { name: 'Add', exact: true });
  const start = await order(plan(page));

  // A name the plan has already is not added twice.
  await typed.fill('front WING');
  await expect(plan(page)).toContainText('Front wing is there already.');
  await expect(add).toBeDisabled();
  await typed.fill('Vorderer Träger');
  await typed.press('Enter');
  await expect(typed).toHaveValue('');
  await expect.poll(() => order(plan(page))).toEqual([...start, 'vorderer_traeger']);
  await expect(entry(plan(page), 'vorderer_traeger')).toContainText('Vorderer Träger');

  // Behind another one by the menu, and up by one.
  await plan(page).getByRole('button', { name: 'Vorderer Träger' }).click();
  const form = entry(plan(page), 'vorderer_traeger');
  await form.getByRole('combobox', { name: 'Comes after' }).selectOption({ label: 'Chassis' });
  await form.getByRole('button', { name: 'Move up' }).click();
  await expect.poll(async () => (await order(plan(page))).slice(0, 3)).toEqual(['fit_coupon', 'vorderer_traeger', 'chassis']);

  // What it needs: not what needs it.
  const needs = form.getByRole('combobox', { name: 'Needs first: add an entry' });
  await needs.selectOption('fit_coupon');
  await expect(form.getByRole('button', { name: 'Take out Print the fit coupon' })).toBeVisible();
  await expect(form.getByRole('textbox', { name: 'Name', exact: true })).toHaveValue('Vorderer Träger');
  await form.getByRole('textbox', { name: 'Name', exact: true }).fill('Front beam');
  await form.getByRole('textbox', { name: 'Name', exact: true }).press('Enter');
  await expect(form).toContainText('Front beam');
  await form.getByRole('textbox', { name: 'Note' }).fill('<b>3 mm</b>');
  await form.getByRole('textbox', { name: 'Note' }).blur();

  // Each was a step of its own, and each goes back.
  const labels = ['add Vorderer Träger', 'move Vorderer Träger', 'move Vorderer Träger', 'change Vorderer Träger', 'rename Vorderer Träger to Front beam', 'change Front beam'];
  await expect.poll(async () => (await sent(page, 'edit_call')).map((c) => (c as { label: string }).label)).toEqual(labels.map((l) => `Plan: ${l}`));
  await form.getByRole('button', { name: 'Remove from the plan' }).click();
  await expect.poll(() => order(plan(page))).toEqual(start);
  await undo(page).click();
  await expect(form).toContainText('Front beam');
  for (let i = labels.length; i > 0; i -= 1) await undo(page).click();
  await expect.poll(() => order(plan(page))).toEqual(start);
  await expect(undo(page)).toBeDisabled();
  expect(errors).toEqual([]);
});

test('an entry cannot need one that needs it, and a part keeps its own name', async ({ page }) => {
  const { errors } = await openPlan(page);
  await edit(page);
  const chassis = entry(plan(page), 'chassis');
  await chassis.getByRole('button').first().click();
  const choices = chassis.getByRole('combobox', { name: 'Needs first: add an entry' }).locator('option');
  await expect(choices.filter({ hasText: 'Rear wing' })).toBeDisabled();
  await expect(choices.filter({ hasText: 'Print the fit coupon' })).toBeEnabled();
  // It exists, so another name goes to the part itself (D-03).
  await chassis.getByRole('textbox', { name: 'Name', exact: true }).fill('Floor');
  await chassis.getByRole('textbox', { name: 'Name', exact: true }).press('Enter');
  await expect(chassis).toContainText('Floor');
  expect(await sent(page, 'edit_call')).toMatchObject([{ tool: 'set_name', input: { part: 'chassis', name: 'Floor' } }]);
  // Out of the plan, the part itself stays.
  await chassis.getByRole('button', { name: 'Remove from the plan' }).click();
  await expect(chassis).toHaveCount(0);
  await expect(plan(page)).toContainText('Not in the plan: Wheel, Floor');
  await overview(page);
  await expect(plan(page).locator('[data-part="chassis"]')).toContainText('Floor');
  await tab(page, 'Workspace').click();
  await expect(project(page).getByRole('button', { name: 'Floor', exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test('two quick edits do not undo each other', async ({ page }) => {
  await openPlan(page);
  await edit(page);
  await question(plan(page), 'motor').getByRole('button', { name: 'Edit the question' }).click();
  const words = question(plan(page), 'motor').getByRole('textbox', { name: 'Question' });
  const proposal = question(plan(page), 'motor').getByRole('textbox', { name: 'Proposed answer' });
  // The core has not answered the first edit when the others are made, so the window still shows the old question.
  await page.evaluate(() => {
    (window as { release?: () => void }).release = window.__acwMockCore!.hold('edit_call');
  });
  await words.fill('Which motor, and where?');
  await words.press('Enter');
  await proposal.fill('A 3650, behind the driver');
  await proposal.press('Enter');
  await question(plan(page), 'tyres').getByRole('button', { name: 'Use proposal' }).click();
  await page.evaluate(() => (window as { release?: () => void }).release?.());
  await expect(question(plan(page), 'tyres')).toHaveAttribute('data-open', 'false');
  await expect(question(plan(page), 'motor')).toContainText('Which motor, and where?');
  await expect(question(plan(page), 'motor')).toContainText('A 3650, behind the driver');
});

test('the next part starts with the assistant or by hand, and takes the name the plan gave it', async ({ page }) => {
  const { errors } = await openPlan(page);
  await edit(page);
  const servo = entry(plan(page), 'servo_mount');
  await servo.getByRole('button').first().click();
  await servo.getByRole('button', { name: 'Build with the assistant' }).click();
  // The request is written, not sent, and does not quote the plan's note (NF-12).
  await expect(box(page)).toHaveValue('Build the part Steering servo mount (id servo_mount) from the project plan.');
  expect(await sent(page, 'chat_send')).toEqual([]);

  await servo.getByRole('button', { name: 'Build by hand' }).click();
  // The part is there, the form for its first shape is open, and the plan gave way.
  await expect(plan(page)).toHaveCount(0);
  await expect(project(page).getByRole('button', { name: 'Steering servo mount', exact: true })).toBeVisible();
  await expect(page.getByRole('dialog', { name: 'Add a shape', exact: true })).toBeVisible();
  await tab(page, 'Plan').click();
  await edit(page);
  await expect(servo).toContainText('Planned');
  // It has no shape yet, so both ways to build it are still there. By hand opens the form again, for the same part.
  await servo.getByRole('button').first().click();
  await expect(servo.getByRole('button', { name: 'Build with the assistant' })).toBeVisible();
  await servo.getByRole('button', { name: 'Build by hand' }).click();
  await expect(plan(page)).toHaveCount(0);
  await expect(page.getByRole('dialog', { name: 'Add a shape', exact: true })).toBeVisible();
  expect((await sent(page, 'edit_call')).filter((args) => (args as { tool: string }).tool === 'create_part')).toHaveLength(1);
  expect(errors).toEqual([]);
});

test('a task is ticked off, and a deleted part stays in the plan as planned', async ({ page }) => {
  const { errors } = await openPlan(page);
  await edit(page);
  const coupon = entry(plan(page), 'fit_coupon').getByRole('checkbox', { name: 'Task' });
  await expect(coupon).toBeChecked();
  await coupon.click();
  await expect(coupon).not.toBeChecked();
  await overview(page);
  await expect(next(page)).toHaveText('Print the fit coupon');
  await plan(page).getByRole('button', { name: 'Mark as done' }).click();
  await expect(next(page)).toHaveAttribute('data-entry', 'chassis');
  await edit(page);
  await expect(coupon).toBeChecked();

  const rev = (await inCore(page)).revision!;
  await page.evaluate(
    (based_on) => window.__acwMockCore?.invoke('edit_call', { tool: 'delete_part', input: { part: 'nose' }, label: 'Delete Nose', confirmed: true, based_on }),
    rev,
  );
  await expect(entry(plan(page), 'nose')).toContainText('Planned');
  await undo(page).click();
  await expect(entry(plan(page), 'nose')).toContainText('Checked');
  expect(errors).toEqual([]);
});

test('questions are added, changed and removed by hand', async ({ page }) => {
  const { errors } = await openPlan(page);
  await edit(page);
  await plan(page).getByRole('button', { name: 'Add a question' }).click();
  const form = plan(page).getByRole('form', { name: 'Add a question' });
  await form.getByRole('textbox', { name: 'Question' }).fill('Which battery?');
  await expect(form.getByRole('button', { name: 'Add', exact: true })).toBeDisabled();
  await form.getByRole('textbox', { name: 'Proposed answer' }).fill('A 2S pack');
  await form.getByRole('button', { name: 'Add', exact: true }).click();
  const battery = question(plan(page), 'question_4');
  await expect(battery).toContainText('Proposed: A 2S pack');
  await battery.getByRole('button', { name: 'Edit the question: Which battery?' }).click();
  await battery.getByRole('combobox', { name: 'Holds up: add an entry' }).selectOption('servo_mount');
  await expect(entry(plan(page), 'servo_mount')).toContainText('Waits for an answer: Which battery?');
  await battery.getByRole('button', { name: 'Remove the question' }).click();
  await expect(battery).toHaveCount(0);
  await expect(entry(plan(page), 'servo_mount')).not.toContainText('Waits');
  expect(errors).toEqual([]);
});

test('the plan gives way to the model, and the palette and the keyboard reach it', async ({ page }) => {
  const { errors } = await openPlan(page);
  await expect(tab(page, 'Plan')).toHaveAttribute('aria-pressed', 'true');
  await tab(page, 'Workspace').click();
  await expect(plan(page)).toHaveCount(0);
  // The modes stand beside the plan's tab there, and one of them leaves it too.
  await expect(tab(page, 'Plan')).toHaveAttribute('aria-pressed', 'false');
  await tab(page, 'Plan').click();
  await expect(plan(page)).toBeVisible();
  await page.keyboard.press('Control+2');
  await expect(plan(page)).toHaveCount(0);
  await expect(page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name: 'Assemble' })).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.press('Control+k');
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  await palette.getByRole('combobox').fill('project plan');
  await palette.getByRole('option', { name: 'Project plan' }).first().click();
  await expect(plan(page)).toBeVisible();
  // A part of it shows in the view.
  await column(page, 'Checked').getByRole('button', { name: 'Nose' }).click();
  await expect(plan(page)).toHaveCount(0);
  await expect(header(page).getByTestId('selected-part')).toContainText('Nose');
  expect(errors).toEqual([]);
});

test('a project without a plan opens in the workspace, and its plan says how to get one', async ({ page }) => {
  const { errors } = await openProject(page, 'gearbox');
  await expect(plan(page)).toHaveCount(0);
  await expect(project(page)).toBeVisible();
  await tab(page, 'Plan').click();
  await expect(plan(page)).toContainText('This project has no plan yet.');
  await plan(page).getByRole('button', { name: 'Ask the assistant' }).click();
  await expect(box(page)).toHaveValue('Make a project plan for what I want to build: ');
  await plan(page).getByRole('button', { name: 'Add to the plan' }).click();
  await edit(page);
  await expect(entry(plan(page), 'motor_mount')).toContainText(called('motor_mount'));
  // The next project opens with its own plan, as the page starts: nothing is edited there.
  await page.evaluate(() => window.__acwMockCore?.invoke('project_open', { folder: '/projects/planned-car' }));
  await expect(header(page)).toContainText('planned-car');
  await expect(next(page)).toHaveAttribute('data-entry', 'chassis');
  await expect(plan(page).getByRole('button', { name: 'Edit plan' })).toBeVisible();
  // And one without a plan in the workspace.
  await page.evaluate(() => window.__acwMockCore?.invoke('project_open', { folder: '/projects/car' }));
  await expect(project(page)).toBeVisible();
  await expect(plan(page)).toHaveCount(0);
  expect(errors).toEqual([]);
});
