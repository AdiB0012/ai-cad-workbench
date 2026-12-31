import { expect, test, type Page } from '@playwright/test';
import { called, open } from './app';

// What a part takes to print (F-510): the time, the filament with its
// support and the cost, as the user's slicer works them out in the
// background. They show at the open part, on the printer's card in Print
// prep and in the preview, before and after. The core runs the slicer; the
// mocked computer has Bambu Studio, and its numbers follow the part's mass.

const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const banner = (page: Page) => page.getByRole('banner');
const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings' });
const slicers = (page: Page) => settings(page).getByRole('region', { name: 'Slicer' });
const facts = (page: Page, part = 'motor_mount') => project(page).locator(`[data-slicing="${part}"]`);
const fact = (page: Page, name: string) => facts(page).locator('dl > div').filter({ hasText: name }).locator('dd');
const card = (page: Page) => project(page).getByRole('region', { name: 'Printer', exact: true });
const price = (page: Page) => settings(page).getByLabel('For 1 kg');
const save = (page: Page) => settings(page).getByRole('button', { name: 'Save', exact: true });

async function openGearbox(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(banner(page)).toContainText('gearbox');
  return opened;
}

const sliceAs = (page: Page, says: 'numbers' | 'bare' | 'waits' | { code: 'failed' | 'no_printer' | 'too_slow'; slicer: string; detail: string | null }) =>
  page.evaluate((how) => window.__acwMockCore?.sliceAs(how), says);

const sent = (page: Page, command: string) =>
  page.evaluate((name) => window.__acwMockCore?.calls.filter((c) => c.command === name).map((c) => c.args) ?? [], command);

async function openSettings(page: Page, section: string) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await settings(page).getByRole('navigation').getByRole('button', { name: section }).click();
}

/** What a part shows: its time in minutes and seconds, and its filament in grams. */
async function shown(page: Page): Promise<{ seconds: number; grams: number }> {
  const [, minutes, seconds, grams] = /(\d+) min (\d+) s · (\d+\.\d) g/.exec((await facts(page).innerText()).trim()) ?? [];
  return { seconds: Number(minutes) * 60 + Number(seconds), grams: Number(grams) };
}

test('the open part says what it takes to print, and with which presets', async ({ page }) => {
  const { errors, outside } = await openGearbox(page);
  await sliceAs(page, 'waits');
  await expect(facts(page)).toHaveText('Print time: the slicer is working it out…');
  await sliceAs(page, 'numbers');
  await expect(facts(page)).toHaveText(/^\d+ min \d+ s · \d+\.\d g\s*Bambu Studio · 0\.20mm Standard @BBL X1C$/);
  await expect(facts(page).locator('p').first()).toHaveAttribute(
    'title',
    /Bambu Studio worked this out in the background: .*\nPrinter “.*0\.4 nozzle”, print settings “0\.20mm Standard @BBL X1C”, filament “Bambu PLA Basic @BBL X1C”\.\n/,
  );
  // A thicker base takes longer and weighs more, as soon as the part has changed.
  const before = await shown(page);
  await page.evaluate(async () => {
    const core = window.__acwMockCore!;
    const { slices } = await core.invoke('project_snapshot');
    await core.invoke('edit_call', { tool: 'set_parameter', input: { name: 'base_t', value: '8 mm' }, label: 'Set base_t', based_on: slices.project!.revision });
  });
  await expect.poll(async () => (await shown(page)).seconds).toBeGreaterThan(before.seconds);
  expect((await shown(page)).grams).toBeGreaterThan(before.grams);
  // Undo brings the version back, and its numbers with it.
  await banner(page).getByRole('button', { name: 'Undo' }).click();
  await expect.poll(() => shown(page)).toEqual(before);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a slicer that fails is a note, and slicing again is one click', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await sliceAs(page, { code: 'no_printer', slicer: 'OrcaSlicer', detail: 'no preset for "Bambu Lab P1S 0.4 nozzle"' });
  await expect(facts(page).locator('p')).toHaveText('No print time: OrcaSlicer has no preset for this printer and nozzle.');
  // The slicer's own words, in English, are the tooltip.
  await expect(facts(page).locator('p')).toHaveAttribute('title', 'no preset for "Bambu Lab P1S 0.4 nozzle"');
  // Nothing waits for it: the part keeps its status and its button to the slicer.
  await expect(project(page).locator('.status').first()).toHaveText('Checked');
  await expect(project(page).getByRole('button', { name: 'Open Motor mount in Bambu Studio' })).toBeEnabled();
  await facts(page).getByRole('button', { name: 'Slice again' }).click();
  await expect.poll(() => sent(page, 'slicing_again')).toHaveLength(1);
  await sliceAs(page, 'numbers');
  await expect(facts(page)).toContainText(' min ');
  await expect(facts(page).getByRole('button')).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('without a slicer the part says so, and keeps the app’s own estimate', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await page.evaluate(() => window.__acwMockCore?.installApps([]));
  await openSettings(page, 'Printers and calibration');
  await slicers(page).getByRole('button', { name: 'Look again' }).click();
  await page.keyboard.press('Escape');
  // The numbers' two lines may still be there for a moment.
  await expect(facts(page).locator('p')).toHaveCount(1);
  await expect(facts(page).locator('p')).toHaveText('No print time: no slicer was found on this computer.');
  await expect(project(page).getByText(/^≈ \d+(\.\d+)? g/)).toBeVisible();
  await facts(page).getByRole('button', { name: 'Slicer settings…' }).click();
  await expect(slicers(page)).toBeVisible();
  expect(errors).toEqual([]);
});

test('Print prep shows the numbers one by one, and asks for the price', async ({ page }) => {
  const { errors, outside } = await openGearbox(page);
  await page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name: 'Print prep' }).click();
  await project(page).locator('[data-prep-part="motor_mount"]').getByRole('button').first().click();
  await expect(card(page)).toContainText('Bambu Studio · 0.20 mm layers');
  await expect(fact(page, 'Print time')).toHaveText(/^\d+ min \d+ s$/);
  await expect(fact(page, 'Filament')).toHaveText(/^\d+\.\d g$/);
  await expect(fact(page, 'Support')).toHaveText('none');

  // The click leads to the field, with the cursor in it.
  await fact(page, 'Cost').getByRole('button', { name: 'Set the price of PLA…' }).click();
  await expect(settings(page).getByRole('heading', { level: 4 })).toHaveText('PLA');
  await expect(price(page)).toBeFocused();
  await expect(price(page)).toBeInViewport({ ratio: 1 });
  await page.keyboard.type('20');
  await page.keyboard.press('Enter');
  await expect(save(page)).toBeDisabled();
  expect(await sent(page, 'filament_price_set')).toEqual([{ material: 'pla', per_kg: 20, currency: 'EUR' }]);
  // Only the price changed, so the material keeps its source.
  expect(await sent(page, 'materials_save')).toEqual([]);
  await page.keyboard.press('Escape');
  await expect(fact(page, 'Cost')).toHaveText(/^€0\.\d\d$/);

  // Support that a finding asks for is in the filament, and shows by itself.
  await page.evaluate(() =>
    window.__acwMockCore?.checkAs('motor_mount', [{ check: 'overhang', status: 'warn', angle_deg: 90, limit_deg: 45, faces: ['base.side[front]'] }]),
  );
  await expect(fact(page, 'Support')).toHaveText('2.4 g, 1.90 cm³');
  await expect(facts(page).locator('[data-bare]')).toHaveCount(0);

  // A slicer that puts none there leaves the overhang in the air, and the part says so.
  await sliceAs(page, 'bare');
  await expect(fact(page, 'Support')).toHaveText('none');
  const bare = 'The slicer put no supports under what hangs over.';
  await expect(facts(page).locator('[data-bare]')).toContainText(bare);
  await page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name: 'Design' }).click();
  await expect(facts(page).locator('[data-bare]')).toContainText(bare);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the price of a material takes a comma, one currency holds for all, and an empty field takes it back', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await openSettings(page, 'Materials');
  await price(page).fill('cheap');
  await expect(settings(page).getByRole('alert')).toHaveText('Enter a price from 0 to 1,000,000, such as 19.99, or leave it empty.');
  await expect(save(page)).toBeDisabled();
  await price(page).fill('19,99');
  await settings(page).getByLabel('Currency').selectOption('CHF');
  await save(page).click();
  await expect(price(page)).toHaveValue('19.99');
  await settings(page).getByRole('list', { name: 'Materials' }).getByRole('button', { name: 'ASA' }).click();
  await expect(price(page)).toHaveValue('');
  await expect(settings(page).getByLabel('Currency')).toHaveValue('CHF');
  // A value and the price go with one click.
  await settings(page).getByLabel('Perimeters').fill('3');
  await price(page).fill('30');
  await save(page).click();
  await expect.poll(async () => (await sent(page, 'filament_price_set')).length).toBe(2);
  expect(await sent(page, 'materials_save')).toHaveLength(1);
  await expect(settings(page).getByLabel('Perimeters')).toHaveValue('3');
  await expect(price(page)).toHaveValue('30');
  await page.keyboard.press('Escape');
  await expect(facts(page)).toContainText('CHF');
  // No price, no cost.
  await openSettings(page, 'Materials');
  await price(page).fill('');
  await save(page).click();
  await expect(save(page)).toBeDisabled();
  await page.keyboard.press('Escape');
  await expect(facts(page)).not.toContainText('CHF');
  expect(await sent(page, 'filament_price_set')).toEqual([
    { material: 'pla', per_kg: 19.99, currency: 'CHF' },
    { material: 'asa', per_kg: 30, currency: 'CHF' },
    { material: 'pla', per_kg: null, currency: 'CHF' },
  ]);
  expect(errors).toEqual([]);
});

test('a switch keeps the slicer from running', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await expect(facts(page)).toContainText('Bambu Studio');
  await openSettings(page, 'Printers and calibration');
  const button = slicers(page).getByRole('button', { name: 'Work out print time and filament' });
  await expect(button).toHaveAttribute('aria-pressed', 'true');
  await button.click();
  await expect(button).toHaveAttribute('aria-pressed', 'false');
  expect(await sent(page, 'slicing_set')).toEqual([{ on: false }]);
  await page.keyboard.press('Escape');
  await expect(project(page).getByText(/^≈ \d+(\.\d+)? g/)).toBeVisible();
  await expect(facts(page)).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('the preview says what a thicker wall adds in minutes and grams', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await sliceAs(page, 'waits');
  await page.evaluate(() => {
    const call = (id: string, tool: string, input: unknown) => ({ id, tool, input, state: 'ok' as const, code: null, detail: null });
    const plan = { summary: 'A thicker base', steps: ['Set the thickness'], assertions: [] };
    window.__acwMockCore?.scriptReply({ pieces: ['Plan.'], calls: [call('c1', 'submit_plan', plan)] });
    window.__acwMockCore?.scriptReply({ pieces: ['Building.'], calls: [call('c2', 'set_parameter', { name: 'base_t', value: '8 mm' })] });
    window.__acwMockCore?.scriptReply({ pieces: ['Built.'] });
  });
  await page.getByRole('textbox', { name: 'Message to the assistant' }).fill('Make the base thicker.');
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Approve and build' }).click();
  const preview = page.getByRole('region', { name: 'Preview' });
  const row = (name: string) => preview.locator('dl > div').filter({ hasText: `${called('motor_mount')}: ${name}` });
  await expect(row('print time')).toContainText('The slicer is working it out…');
  await sliceAs(page, 'numbers');
  await expect(row('print time in Bambu Studio')).toContainText(/\d+ min \d+ s.*\d+ min \d+ s.*\+(\d+ min )?(\d+ s)?/s);
  await expect(row('filament')).toContainText(/\d+\.\d g.*\d+\.\d g.*\+\d+\.\d g/s);
  // Neither has a price, and neither needs support.
  await expect(row('filament cost')).toHaveCount(0);
  await expect(row('support')).toHaveCount(0);
  // The part itself shows what it takes as it is until the change is accepted.
  const before = await shown(page);
  await page.getByRole('list', { name: 'Conversation' }).getByRole('button', { name: 'Accept' }).click();
  await expect.poll(async () => (await shown(page)).seconds).toBeGreaterThan(before.seconds);
  expect(errors).toEqual([]);
});

test('the numbers speak German (NF-19)', async ({ page }) => {
  await openGearbox(page);
  await page.getByRole('button', { name: 'EN', exact: true }).click();
  const left = page.getByRole('complementary', { name: 'Projekt', exact: true });
  await expect(left.locator('[data-slicing="motor_mount"]')).toHaveText(/^\d+ min \d+ s · \d+\.\d g\s*Bambu Studio/);
  await sliceAs(page, 'waits');
  await expect(left.locator('[data-slicing="motor_mount"]')).toHaveText('Druckzeit: Der Slicer rechnet noch …');
});
