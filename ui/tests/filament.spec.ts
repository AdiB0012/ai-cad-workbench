import { expect, test, type Page } from '@playwright/test';
import type { CommandName } from '../src/lib/core/types';
import { open } from './app';

// Which filament suits a part (F-502, ACW-155), in the target picker: the
// user ticks what the part has to stand, the core ranks the library's
// filaments with their reasons, and a click on one picks it in the form.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const picker = (page: Page) => page.getByRole('dialog', { name: /made for/ });
const advise = (page: Page) => picker(page).getByRole('button', { name: 'Which filament suits best?' });
const tick = (page: Page, need: string) => picker(page).getByRole('checkbox', { name: need, exact: true }).check();
const filaments = (page: Page) => picker(page).getByRole('list', { name: 'Filaments, the best one first' }).getByRole('button');
const filament = (page: Page, id: string) => picker(page).locator(`[data-filament="${id}"]`);
const order = (page: Page) => filaments(page).evaluateAll((rows) => rows.map((row) => row.getAttribute('data-filament')));

async function openPicker(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await panel(page).locator('[data-action="target.choose.motor_mount"]').click();
  return opened;
}

function sent(page: Page, command: CommandName) {
  return page.evaluate(
    (c) => window.__acwMockCore?.calls.filter((call) => call.command === c).map((call) => call.args) ?? [],
    command,
  );
}

test('a mount beside a motor gets ASA or PETG before PLA, each with its reason, and a click picks one', async ({ page }) => {
  const { errors, outside } = await openPicker(page);
  await expect(picker(page)).not.toContainText('What does it have to stand?');
  await advise(page).click();
  await expect(advise(page)).toHaveAttribute('aria-pressed', 'true');
  await expect(picker(page)).toContainText('What does it have to stand?');
  // Nothing is asked before the user says something.
  await expect(filaments(page)).toHaveCount(0);
  expect(await sent(page, 'read_call')).toEqual([]);

  await tick(page, 'Heat');
  await tick(page, 'Must not bend');
  await expect(filaments(page)).toHaveCount(6);
  expect(await order(page)).toEqual(['asa', 'abs', 'pa', 'petg', 'pla', 'tpu']);
  await expect(filament(page, 'asa')).toContainText('Best');
  await expect(filament(page, 'asa')).toContainText('Softens at 100 °C, high enough');
  await expect(filament(page, 'asa')).toContainText('Print it with the chamber closed. Dry it first.');
  await expect(filament(page, 'pla')).toContainText('Softens at 57 °C, too soon');
  await expect(filament(page, 'tpu')).toContainText('Not known where it softens');
  await expect(picker(page).getByText('Best', { exact: true })).toHaveCount(1);
  await expect(picker(page).getByRole('list', { name: 'This printer cannot print' })).toHaveText('PA-CF needs a nozzle of hardened steel');

  // The part's own PLA is the one that shows as picked.
  await expect(filament(page, 'pla')).toHaveAttribute('aria-pressed', 'true');
  await filament(page, 'asa').click();
  await expect(filament(page, 'asa')).toHaveAttribute('aria-pressed', 'true');
  await expect(picker(page).getByLabel('Material', { exact: true })).toHaveValue('asa');
  await expect(picker(page).getByRole('checkbox', { name: /Same as the project/ })).not.toBeChecked();
  // Nothing changes before the user's click on Change (F-209).
  expect(await sent(page, 'edit_call')).toEqual([]);
  await picker(page).getByRole('button', { name: 'Change', exact: true }).click();
  await expect(picker(page)).toHaveCount(0);
  await expect(panel(page).locator('[data-action="target.choose.motor_mount"]')).toContainText('ASA');
  const edits = (await sent(page, 'edit_call')) as { tool: string; input: Record<string, unknown> }[];
  expect(edits).toHaveLength(1);
  expect(edits[0]).toMatchObject({ tool: 'set_target', input: { part: 'motor_mount', material: 'asa' } });
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a tyre gets TPU, and a part is either stiff or flexible', async ({ page }) => {
  await openPicker(page);
  await advise(page).click();
  await tick(page, 'Must not bend');
  await tick(page, 'Must bend');
  await expect(picker(page).getByRole('checkbox', { name: 'Must not bend' })).not.toBeChecked();
  await tick(page, 'Rubbing');
  await expect(filament(page, 'tpu')).toContainText('Best');
  expect((await order(page))[0]).toBe('tpu');
  await expect(filament(page, 'tpu')).toContainText('Bends like rubber: modulus 9.8 MPa');
});

test('the answer goes by the printer and the nozzle picked now, before they are set', async ({ page }) => {
  await openPicker(page);
  await advise(page).click();
  await tick(page, 'Weight and pull');
  await expect(filament(page, 'pa-cf')).toHaveCount(0);
  await picker(page).getByLabel('Nozzle', { exact: true }).selectOption('0.4 mm hardened steel nozzle');
  await expect(filament(page, 'pa-cf')).toContainText('Best');
  await expect(picker(page)).not.toContainText('This printer cannot print');
  await picker(page).getByLabel('Printer', { exact: true }).selectOption('Bambu Lab P1P');
  await expect(picker(page).getByRole('list', { name: 'This printer cannot print' }).getByRole('listitem')).toHaveCount(4);
  await expect(picker(page)).toContainText('ASA needs a printer with a closed chamber');
});

test('a temperature counts, one that is no number is named, and where none stands it the closest comes first', async ({ page }) => {
  await openPicker(page);
  await advise(page).click();
  await expect(picker(page).getByLabel('How hot, in °C')).toHaveCount(0);
  await tick(page, 'Heat');
  const heat = picker(page).getByLabel('How hot, in °C');
  await heat.fill('45');
  await expect(filament(page, 'pla')).toContainText('Softens at 57 °C, high enough');
  await heat.fill('hot');
  await expect(heat).toHaveAttribute('aria-invalid', 'true');
  await expect(picker(page)).toContainText('Enter a temperature, such as 60.');
  await expect(filaments(page)).toHaveCount(0);
  await heat.fill('250');
  await expect(picker(page)).toContainText('None of them stands all of this. The first one comes closest.');
  await expect(picker(page).getByText('Best', { exact: true })).toHaveCount(0);
  expect((await order(page))[0]).toBe('pa');
});

test('the command palette opens it for the part in view, for the keys alone', async ({ page }) => {
  await openPicker(page);
  await page.keyboard.press('Escape');
  await expect(picker(page)).toHaveCount(0);
  await panel(page).getByRole('button', { name: 'Motor mount', exact: true }).click();
  await page.keyboard.press('Control+K');
  await page.getByRole('combobox').fill('which filament');
  await page.keyboard.press('Enter');
  await expect(picker(page)).toContainText('What Motor mount is made for');
  await expect(picker(page).getByRole('checkbox', { name: 'Heat' })).toBeFocused();
  await page.keyboard.press('Space');
  await expect(filament(page, 'asa')).toContainText('Best');
  // The button that sets it stays in sight below the long list.
  const change = picker(page).getByRole('button', { name: 'Change', exact: true });
  await filament(page, 'asa').click();
  await expect(change).toBeInViewport({ ratio: 1 });
  await page.keyboard.press('Escape');
  await expect(picker(page)).toHaveCount(0);
});

test('a question the core cannot answer says so', async ({ page }) => {
  await openPicker(page);
  await advise(page).click();
  await page.evaluate(() => window.__acwMockCore?.failReads({ code: 'unknown', detail: 'the core is gone' }));
  await tick(page, 'Sun');
  await expect(picker(page).getByRole('alert')).toHaveText(/could not rank the filaments/);
});

test('the reasons and the needs are in German (NF-19)', async ({ page }) => {
  await openPicker(page);
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: 'EN', exact: true }).click();
  await page.locator('[data-action="target.choose.motor_mount"]').first().click();
  await page.getByRole('button', { name: 'Welches Filament passt am besten?' }).click();
  await page.getByRole('checkbox', { name: 'Hitze' }).check();
  await page.getByRole('checkbox', { name: 'Muss leicht sein' }).check();
  await expect(page.locator('[data-filament="asa"]')).toContainText('Wird bei 100 °C weich, hoch genug');
  await expect(page.locator('[data-filament="pla"]')).toContainText('Weder leicht noch schwer: 1,24 g/cm³');
  await expect(page.getByRole('list', { name: 'Dieser Drucker druckt nicht' })).toHaveText('PA-CF braucht eine Düse aus gehärtetem Stahl');
});
