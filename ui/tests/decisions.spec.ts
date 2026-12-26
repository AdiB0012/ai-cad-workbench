import { expect, test, type Page } from '@playwright/test';
import { heldReply, open, undone } from './app';

// What the project remembers (F-212): the assistant offers what the user
// decided for the whole project, a click keeps it, and the project panel
// lists it, to be added to, changed and taken off. One that came with the
// project waits for the user's word (NF-12).

const header = (page: Page) => page.getByRole('banner');
const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const box = (page: Page) => assistant(page).getByRole('textbox', { name: 'Message to the assistant' });
const card = (page: Page) => assistant(page).getByRole('region', { name: 'Something to remember' });
const section = (page: Page) => project(page).getByRole('region', { name: 'Decisions', exact: true });
const row = (page: Page, text: string) => section(page).locator('[data-decision]').filter({ hasText: text });
const undo = (page: Page) => header(page).getByRole('button', { name: 'Undo' });
const M3 = 'Always M3 screws in heat inserts';

async function openProject(page: Page, name: string) {
  const opened = await open(page);
  await page.evaluate((n) => window.__acwMockCore?.pickFolder(`/projects/${n}`), name);
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(header(page)).toContainText(name);
  return opened;
}

/** The decisions as the core has them. */
const inCore = (page: Page) =>
  page.evaluate(async () => (await window.__acwMockCore!.invoke('project_snapshot')).slices.decisions.map(({ decision, own }) => [decision, own]));

const call = (input: unknown) => ({ id: 'offer', tool: 'propose_decision', state: 'ok' as const, detail: null, code: null, input });

/** Sends `text`, and the assistant offers `input` before it goes on. */
async function offer(page: Page, input: unknown, text = 'In this project always M3 with heat inserts.') {
  await page.evaluate((c) => window.__acwMockCore?.scriptReply({ pieces: ['Understood.'], calls: [c] }), call(input));
  await box(page).fill(text);
  await box(page).press('Enter');
  await expect(card(page).last()).toHaveAttribute('data-state', 'offered');
  await expect(assistant(page).getByText('Done.', { exact: true }).last()).toBeVisible();
}

for (const colorScheme of ['light', 'dark'] as const) {
  test(`an offer keeps nothing until the user clicks, and undo takes it back, in the ${colorScheme} theme`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme });
    const { errors, outside } = await openProject(page, 'gearbox');
    await expect(section(page)).toContainText('Nothing yet.');
    await offer(page, { decision: M3, why: 'One key for the whole car' });
    await expect(card(page)).toContainText('Remember this for the whole project?');
    await expect(card(page)).toContainText('Why: One key for the whole car');
    // Nothing waits for it: the next message can be sent.
    await expect(box(page)).toBeEnabled();
    expect(await inCore(page)).toEqual([]);
    await info.attach(`offer, ${colorScheme}`, { body: await page.screenshot(), contentType: 'image/png' });

    await card(page).getByRole('button', { name: 'Remember', exact: true }).click();
    await expect(card(page)).toHaveAttribute('data-state', 'kept');
    await expect(card(page)).toContainText(`Remembered for the project: “${M3}”`);
    await expect(card(page).getByRole('button')).toHaveCount(0);
    await expect(row(page, M3)).toContainText('One key for the whole car');
    await expect(row(page, M3)).toContainText('Today');
    await undo(page).click();
    await expect(row(page, M3)).toHaveCount(0);
    await page.getByRole('tab', { name: 'History' }).click();
    await expect(undone(page)).toHaveText([`Remember “${M3}”`]);
    expect(errors).toEqual([]);
    expect(outside).toEqual([]);
  });
}

test('an offer waits while the assistant is at work, and a no keeps nothing', async ({ page }) => {
  await openProject(page, 'gearbox');
  await page.evaluate((c) => window.__acwMockCore?.scriptReply({ pieces: ['Understood.'], calls: [c] }), call({ decision: M3 }));
  const go = await heldReply(page, { pieces: ['Which motor is it?'] });
  await box(page).fill('Always M3.');
  await box(page).press('Enter');
  const no = card(page).getByRole('button', { name: 'No', exact: true });
  await expect(no).toBeDisabled();
  await expect(no).toHaveAttribute('title', 'The assistant is at work. Wait for it, or stop it first.');
  await go();
  await no.click();
  await expect(card(page)).toHaveAttribute('data-state', 'declined');
  await expect(card(page)).toContainText('Not remembered');
  expect(await inCore(page)).toEqual([]);
});

test('an offer that changes a decision takes its place', async ({ page }) => {
  await openProject(page, 'decided');
  await offer(page, { decision: 'Always M4 screws', replaces: 1 }, 'From now on M4.');
  await expect(card(page)).toContainText(`In place of “${M3}”`);
  await card(page).getByRole('button', { name: 'Remember', exact: true }).click();
  await expect(row(page, 'Always M4 screws')).toHaveAttribute('data-decision', '0');
  await expect(row(page, M3)).toHaveCount(0);
  await expect(section(page).locator('[data-decision]')).toHaveCount(3);
});

test('after a picture, the card asks whether the user decided it (NF-12)', async ({ page }) => {
  await openProject(page, 'gearbox');
  await page.evaluate(() => window.__acwMockCore?.pickImage({ name: 'sketch.png', media_type: 'image/png', bytes: 2048 }));
  await assistant(page).getByRole('button', { name: 'Attach' }).click();
  await expect(assistant(page).getByText('sketch.png')).toBeVisible();
  await offer(page, { decision: M3 }, 'As in the sketch.');
  await expect(card(page)).toContainText('Did you decide this for the whole project?');
  await expect(card(page)).toContainText('this may not be your decision');
  await card(page).getByRole('button', { name: 'Yes, remember it' }).click();
  expect(await inCore(page)).toEqual([[M3, true]]);
});

test('the user adds a decision, changes it and takes it off by hand', async ({ page }) => {
  await openProject(page, 'gearbox');
  const add = section(page).getByRole('button', { name: 'Add a decision' });
  await add.click();
  const form = section(page).getByRole('form');
  const what = form.getByRole('textbox', { name: 'Decision' });
  await expect(what).toBeFocused();
  await expect(form.getByRole('button', { name: 'Save' })).toBeDisabled();
  await what.fill('  Walls of   2 mm ');
  await form.getByRole('textbox', { name: 'Why (optional)' }).fill('They hold better');
  await page.keyboard.press('Enter');
  await expect(form).toHaveCount(0);
  await expect(row(page, 'Walls of 2 mm')).toContainText('They hold better');
  // The focus stands at the new row, not in a field, so Ctrl+Z is undo.
  await expect(row(page, 'Walls of 2 mm').getByRole('button', { name: 'Change “Walls of 2 mm”' })).toBeFocused();

  await add.click();
  await what.fill('walls of 2 mm.');
  await expect(form).toContainText('That is on the list already.');
  await expect(form.getByRole('button', { name: 'Save' })).toBeDisabled();
  await page.keyboard.press('Escape');
  await expect(form).toHaveCount(0);
  await expect(add).toBeFocused();

  await row(page, 'Walls of 2 mm').getByRole('button', { name: 'Change “Walls of 2 mm”' }).click();
  await expect(what).toHaveValue('Walls of 2 mm');
  await what.fill('Walls of 3 mm');
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(row(page, 'Walls of 3 mm')).toContainText('They hold better');
  await row(page, 'Walls of 3 mm').getByRole('button', { name: 'Remove “Walls of 3 mm”' }).click();
  await expect(section(page)).toContainText('Nothing yet.');
  await undo(page).click();
  await expect(row(page, 'Walls of 3 mm')).toBeVisible();
});

test('a decision that came with the project counts once the user confirms it (NF-12)', async ({ page }, info) => {
  await openProject(page, 'decided');
  const theirs = row(page, 'All parts in PETG');
  await expect(theirs).toContainText('The assistant does not know it until you confirm it.');
  await expect(row(page, M3).getByRole('button', { name: 'Confirm' })).toHaveCount(0);
  await info.attach('decisions', { body: await page.screenshot(), contentType: 'image/png' });
  await theirs.getByRole('button', { name: 'Confirm' }).click();
  await expect(theirs.getByRole('button', { name: 'Confirm' })).toHaveCount(0);
  expect(await inCore(page)).toContainEqual(['All parts in PETG', true]);
  // It is no change of the project.
  await expect(undo(page)).toBeDisabled();
});

test('the palette adds a decision, also with the section folded away', async ({ page }) => {
  await openProject(page, 'gearbox');
  await section(page).getByRole('button', { name: /^Decisions/ }).click();
  await expect(section(page)).not.toContainText('Nothing yet.', { useInnerText: true });
  await page.keyboard.press('Control+k');
  await page.keyboard.type('Add a decision');
  await page.keyboard.press('Enter');
  await expect(section(page).getByRole('textbox', { name: 'Decision' })).toBeFocused();
});
