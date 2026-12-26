import { expect, test, type Locator, type Page } from '@playwright/test';
import { called, open } from './app';

// "Why?" on a value: the app answers from the project's own records, without
// a model (F-208). Every answer here shows with no message sent to one. What
// the core answers is tested in crates/acw-tools/tests/explain_value.rs, and
// its words in src/lib/explain.test.ts.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const checks = (page: Page) => page.getByRole('region', { name: 'Checks and history' });
const part = (page: Page, id: string) => panel(page).getByRole('button', { name: called(id), exact: true });
const properties = (page: Page) => panel(page).getByRole('region', { name: 'Properties' });
const why = (within: Locator, about: string | RegExp) => within.getByRole('group', { name: about });
const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant' });

async function openProject(page: Page, name: string) {
  const opened = await open(page);
  await page.evaluate((n) => window.__acwMockCore?.pickFolder(`/projects/${n}`), name);
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText(name);
  return opened;
}

async function pick(page: Page, id: string, feature: string): Promise<void> {
  await part(page, id).click();
  await page.locator(`[data-feature="${id}.${feature}"]`).click();
  await expect(properties(page)).toBeVisible();
}

/** What was sent to a model. */
const messages = (page: Page) => page.evaluate(() => window.__acwMockCore?.calls.filter((c) => c.command === 'chat_send') ?? []);

test("an insert's hole answers with the insert, the material, the row of the fit table and that it is a default", async ({ page }) => {
  const { errors, outside } = await openProject(page, 'enclosure');
  await pick(page, 'lid', 'inserts');

  // No input holds the hole's size, so it stands below them.
  const worked = properties(page).getByRole('list', { name: 'Worked out by the app' });
  await expect(worked).toContainText('Diameter 4.404 mm');
  const ask = worked.getByRole('button', { name: 'Why is Diameter 4.404 mm?' });
  await ask.click();
  const answer = why(properties(page), 'Why: Diameter 4.404 mm');
  await expect(answer).toBeInViewport();
  await expect(answer).toContainText('= 4.00 mm hole its maker asks for + 2 × 0.202 mm hole shrink');
  await expect(answer).toContainText('Heat-insert hole, M3x5.7');
  await expect(answer).toContainText('Default, not calibrated');
  await expect(answer).toContainText('Hole shrink: 0.202 mm per side at 4.00 mm, from 0.186 mm in the table');
  await expect(answer).toContainText('Bambu Lab P1S · 0.4 mm nozzle · PETG');
  await expect(answer).toContainText('“Inserts for the screws that hold the cover”');
  await expect(answer).toContainText(/The assistant set it · Dec 18, 2026.*Assistant: Lid and cover for the box/);
  // The titles of what was published stay folded.
  await expect(answer.getByText("CNC Kitchen's drawing", { exact: false })).toBeHidden();
  await answer.getByText(/^Published in/).click();
  await expect(answer.getByText("CNC Kitchen's drawing", { exact: false })).toBeVisible();

  // Escape closes it, and the button that asked has the focus again.
  await page.keyboard.press('Escape');
  await expect(answer).toHaveCount(0);
  await expect(ask).toBeFocused();
  await expect(ask).toHaveAttribute('aria-pressed', 'false');

  // Its size asks about all its numbers.
  await properties(page).getByRole('button', { name: 'Why is Size M3?' }).click();
  await expect(why(properties(page), 'Why: Size M3')).toContainText('Depth 6.70 mm');
  expect(await messages(page)).toEqual([]);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a size the user typed says so and when, and follows an undo', async ({ page }) => {
  const { errors } = await openProject(page, 'enclosure');
  await pick(page, 'lid', 'plate');
  await properties(page).getByRole('button', { name: /^Why is Distance / }).click();
  const answer = why(properties(page), /^Why: Distance/);
  await expect(answer).toContainText(/You set it · Dec 18, 2026.*Change Lid · Plate: Distance = 8 mm/);
  await expect(answer).toContainText('“Lid thick enough for the inserts”');

  // An edit now: the open answer names it. After an undo it names the one before.
  const field = properties(page).getByRole('textbox', { name: /^Distance/ });
  await field.fill('9');
  await field.press('Enter');
  await expect(answer).toContainText(/You set it.*Plate: Distance = 9 mm/);
  await expect(answer).toHaveAccessibleName('Why: Distance 9 mm');
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(answer).toContainText(/Change Lid · Plate: Distance = 8 mm/);
  expect(errors).toEqual([]);
});

test('a value that follows a parameter names it, and a parameter answers for itself', async ({ page }) => {
  await openProject(page, 'reprint');
  await pick(page, 'motor_mount', 'base');
  await properties(page).getByRole('button', { name: 'Why is Distance base_t?' }).click();
  const answer = why(properties(page), 'Why: Distance base_t');
  await expect(answer).toContainText('base_t = 4.00 mm');
  await expect(answer).toContainText(/Follows\s*base_t: 4 mm/);

  const parameters = panel(page).getByRole('region', { name: 'Parameters' });
  await parameters.getByRole('button', { name: 'Why is hole_n 6.00?' }).click();
  await expect(why(parameters, 'Why: hole_n 6.00')).toContainText(/You set it · Dec 18, 2026.*Set hole_n = 6/);
  // Nobody is named by guess.
  await parameters.getByRole('button', { name: 'Why is plate_h 48.00 mm?' }).click();
  await expect(why(parameters, 'Why: plate_h 48.00 mm')).toContainText("The project's history does not tell who set it.");
  await expect(why(parameters, 'Why: plate_h 48.00 mm')).toContainText('base_t * 12 = 48.00 mm');
  await page.keyboard.press('Escape');
  await expect(why(parameters, 'Why: plate_h 48.00 mm')).toHaveCount(0);
  await expect(parameters.getByRole('button', { name: 'Why is plate_h 48.00 mm?' })).toBeFocused();
});

test("a check's limit names what it is made of", async ({ page }) => {
  const { errors } = await openProject(page, 'enclosure');
  const wall = checks(page).getByRole('region', { name: 'Lid', exact: true }).locator('li[data-check="min_wall"]');
  await wall.getByRole('button', { name: 'Why?' }).click();
  const answer = why(wall, 'Why: Minimum wall');
  await expect(answer).toBeInViewport();
  await expect(answer).toContainText('Thinnest wall 0.84 mm = 2 × 0.42 mm printed line');
  // A limit is nobody's edit.
  await expect(answer).not.toContainText('History');
  // Another one can stand open beside it.
  const overhang = checks(page).getByRole('region', { name: 'Cover', exact: true }).locator('li[data-check="overhang"]');
  await overhang.getByRole('button', { name: 'Why?' }).click();
  await expect(why(overhang, 'Why: Overhangs')).toContainText('Largest overhang 45°');
  await expect(answer).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(why(overhang, 'Why: Overhangs')).toHaveCount(0);
  await expect(overhang.getByRole('button', { name: 'Why?' })).toBeFocused();
  expect(errors).toEqual([]);
});

test('while the earlier sessions are read, the answer says so, and then who it was', async ({ page }) => {
  await openProject(page, 'enclosure');
  const go = await page.evaluateHandle(() => window.__acwMockCore!.holdHistory());
  await pick(page, 'lid', 'plate');
  await properties(page).getByRole('button', { name: /^Why is Distance / }).click();
  const answer = why(properties(page), /^Why: Distance/);
  await expect(answer).toContainText("The project's earlier sessions are still being read.");
  await go.evaluate((read) => read());
  await expect(answer).toContainText('You set it');
});

test('what the assistant set leads to its conversation', async ({ page }) => {
  const { errors } = await openProject(page, 'gearbox');
  const call = (tool: string, input: unknown) => ({ id: 'call-1', tool, input, state: 'ok' as const, code: null, detail: null });
  const plan = {
    summary: 'A thicker base plate',
    steps: ['Make the base 5 mm thick'],
    assertions: [{ id: 'thick', kind: 'size', part: 'motor_mount', axis: 'Z', min_mm: 4.9, max_mm: 5.1 }],
  };
  await page.evaluate(
    (replies) => replies.forEach((reply) => window.__acwMockCore?.scriptReply(reply)),
    [
      { pieces: ['Here is the plan.'], calls: [call('submit_plan', plan)] },
      { pieces: ['Building.'], calls: [call('set_parameter', { name: 'base_t', value: '5 mm' })] },
      { pieces: ['Built.'] },
    ],
  );
  const box = assistant(page).getByRole('textbox', { name: 'Message to the assistant' });
  await box.fill('Make the base thicker.');
  await box.press('Enter');
  await assistant(page).getByRole('button', { name: 'Approve and build' }).click();
  await assistant(page).getByRole('button', { name: 'Accept' }).first().click();
  await page.evaluate(() => window.__acwMockCore!.invoke('chat_new', { drop_unsaved: false }));
  await expect(assistant(page)).not.toContainText('Make the base thicker.');

  const parameters = panel(page).getByRole('region', { name: 'Parameters' });
  await parameters.getByRole('button', { name: 'Why is base_t 5.00 mm?' }).click();
  const answer = why(parameters, 'Why: base_t 5.00 mm');
  await expect(answer).toContainText(/The assistant set it.*Assistant: A thicker base plate/);
  await answer.getByRole('button', { name: 'Open the conversation' }).click();
  await expect(assistant(page)).toContainText('Make the base thicker.');
  expect(errors).toEqual([]);
});

test('the palette asks about a value too, and shows it (NF-20)', async ({ page }) => {
  await openProject(page, 'reprint');
  await page.keyboard.press('Control+K');
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  await palette.getByRole('combobox').fill('Why is hole_n');
  await page.keyboard.press('Enter');
  await expect(why(panel(page), 'Why: hole_n 6.00')).toContainText('You set it');
});
