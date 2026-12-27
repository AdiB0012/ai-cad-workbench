import { expect, test, type Page } from '@playwright/test';
import type { CommandName } from '../src/lib/core/types';
import { open } from './app';

// Gears in the Design tool bar (F-410; docs/architecture.md, "Design tool
// bar"): a bought pinion and a printed gear, and how far apart the two
// stand. The mocked core answers with fewer steps than the core's own
// numbers; crates/acw-tools/tests/gears.rs holds those.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const bar = (page: Page) => page.getByRole('toolbar', { name: 'Design tools' });
const form = (page: Page, name = 'Gear') => page.getByRole('dialog', { name, exact: true });
const add = (page: Page, name?: string) => form(page, name).getByRole('button', { name: 'Add' });
const feature = (page: Page, id: string) => page.locator(`[data-feature="${id}"]`);

async function openGearbox(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('main').locator('canvas')).toHaveAttribute('data-bodies', '2');
  return opened;
}

const sent = (page: Page, command: CommandName) =>
  page.evaluate((c) => window.__acwMockCore?.calls.filter((call) => call.command === c).map((call) => call.args) ?? [], command);
const edits = async (page: Page) =>
  ((await sent(page, 'edit_call')) as { tool: string; input: Record<string, unknown> }[]).map(({ tool, input }) => ({ tool, input }));

/** Adds a gear of 48 pitch to `part`. */
async function addGear(page: Page, part: string, teeth: string, more: (name: string) => Promise<void>) {
  await panel(page).locator(`[data-action="selection.part.${part}"]`).click();
  await bar(page).getByRole('button', { name: 'Gear' }).click();
  await form(page).getByRole('combobox', { name: 'Stands on' }).selectOption('XY');
  await form(page).getByRole('textbox', { name: 'Pitch' }).fill('48');
  await form(page).getByLabel('Teeth', { exact: true }).fill(teeth);
  await form(page).getByLabel('Width').fill('6');
  await more('gear_1');
  await add(page).click();
  await expect(form(page)).toHaveCount(0);
}

for (const colorScheme of ['light', 'dark'] as const) {
  test.describe(`in the ${colorScheme} theme`, () => {
    test.use({ colorScheme });

    test('a pinion and a gear, and how far apart they stand (F-410, F-902)', async ({ page }, info) => {
      const { errors, outside } = await openGearbox(page);
      // No two gears, no pair: the form says what is missing.
      await bar(page).getByRole('button', { name: 'Gear' }).click();
      await form(page).getByRole('radio', { name: 'Pair' }).check();
      const pair = form(page, 'Pair');
      await expect(pair.getByRole('status')).toHaveText('A pair needs two gears. Add them first: with Pitch or Module above.');
      await expect(add(page, 'Pair')).toBeDisabled();
      await pair.getByRole('button', { name: 'Cancel' }).click();

      await addGear(page, 'motor_mount', '20', async () => {
        // A bought gear fits as it is, so no fit is asked for.
        await expect(form(page).getByLabel('Fit')).toHaveCount(1);
        await form(page).getByLabel('Bought, not printed').check();
        await expect(form(page).getByLabel('Fit')).toHaveCount(0);
        await form(page).getByLabel('Shaft diameter').fill('3,17');
      });
      const other = await panel(page).locator('[data-action^="selection.part."]').evaluateAll((all) => all.map((one) => one.getAttribute('data-action')!.split('.').at(-1)!));
      const spur = other.find((id) => id !== 'motor_mount')!;
      await addGear(page, spur, '80', async () => {
        // The flat of a shaft asks for the shaft it is on.
        await form(page).getByLabel('Across the flat').fill('4,5');
        await expect(add(page)).toBeDisabled();
        await form(page).getByLabel('Shaft diameter').fill('5');
      });
      await expect(feature(page, `${spur}.gear_1`)).toContainText('48P 80T');

      await bar(page).getByRole('button', { name: 'Gear' }).click();
      await form(page).getByRole('radio', { name: 'Pair' }).check();
      // The smaller of the newest two is the pinion.
      await expect(pair.getByLabel('Pinion', { exact: true })).toHaveValue('motor_mount/gear_1');
      await expect(pair.getByLabel('Gear', { exact: true })).toHaveValue(`${spur}/gear_1`);
      const numbers = pair.getByLabel('What the app works out');
      await expect(numbers).toContainText('Distance of the axes26.596 mm');
      await expect(numbers).toContainText('Ratio4 : 1');
      await expect(numbers).toContainText('Slot travel–');
      // Half a range is no range.
      await pair.getByLabel('From, teeth').fill('18');
      await expect(numbers).toContainText('Distance of the axes–');
      await expect(add(page, 'Pair')).toBeDisabled();
      await pair.getByLabel('To, teeth').fill('19');
      await expect(pair.getByRole('status').filter({ hasText: '19' })).toBeVisible();
      await expect(add(page, 'Pair')).toBeDisabled();
      await pair.getByLabel('To, teeth').fill('22');
      await expect(numbers).toContainText(/Slot travel\d/);
      await info.attach(`Pair, ${colorScheme}`, { body: await page.screenshot(), contentType: 'image/png' });
      await page.keyboard.press('Enter');
      await expect(pair).toHaveCount(0);

      const part = { on: { plane: 'XY' }, at_mm: [0, 0], diametral_pitch: 48, width_mm: 6, id: 'gear_1', intent: 'Gear' };
      expect(await edits(page)).toEqual([
        { tool: 'add_gear', input: { ...part, part: 'motor_mount', teeth: 20, bought: true, bore: { diameter_mm: 3.17 } } },
        { tool: 'add_gear', input: { ...part, part: spur, teeth: 80, bore: { diameter_mm: 5, across_flat_mm: 4.5 } } },
        {
          tool: 'gear_mesh',
          input: { name: 'drive', pinion: { part: 'motor_mount', id: 'gear_1' }, gear: { part: spur, id: 'gear_1' }, pinion_teeth: { from: 18, to: 22 } },
        },
      ]);
      // The numbers are parameters now, and the next pair takes another name.
      await bar(page).getByRole('button', { name: 'Gear' }).click();
      await form(page).getByRole('radio', { name: 'Pair' }).check();
      await expect(pair.getByLabel('Name')).toHaveValue('drive_2');
      await page.keyboard.press('Escape');
      await expect(pair).toHaveCount(0);
      expect(errors).toEqual([]);
      expect(outside).toEqual([]);
    });
  });
}
