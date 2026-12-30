import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// What the app does by itself when a part gets too big for its printer
// (F-804, AC-08; docs/architecture.md, "Split parts"): nothing, ask, or split
// it. In the mocked project `gearbox` the motor mount is made 486 mm long,
// which a P1S takes in two pieces. The core's own rules are tested in
// crates/acw-app/src/splitting.rs.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const row = (page: Page, id: string) => panel(page).locator(`li[data-part="${id}"]`);
const checks = (page: Page, id: string) => page.locator(`section.part[data-part="${id}"]`);
const card = (page: Page) => page.getByRole('region', { name: 'A part is too big for its printer', exact: true });
const pieces = (page: Page) => panel(page).locator('li.piece');
const undo = (page: Page) => page.getByRole('banner').getByRole('button', { name: 'Undo' }).click();
const splits = (page: Page) => page.evaluate(() => window.__acwMockCore?.calls.filter((c) => c.command === 'edit_call').map((c) => c.args as { tool: string; label: string }).filter(({ tool }) => tool === 'split_part').map(({ label }) => label));

async function lengthen(page: Page, length_mm: number) {
  await page.evaluate(async (length_mm) => {
    const core = window.__acwMockCore!;
    const { project } = (await core.invoke('project_snapshot')).slices;
    const input = { part: 'motor_mount', id: 'outline', set: { entities: [{ id: 'r', rect: { centre_mm: [0, 0], length_mm, width_mm: 40 } }] } };
    await core.invoke('edit_call', { tool: 'set_feature', input, label: 'Lengthen', based_on: project!.revision } as never);
  }, length_mm);
}

async function start(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(row(page, 'motor_mount')).toBeVisible();
  return opened;
}

async function pickMode(page: Page, name: string) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const settings = page.getByRole('dialog', { name: 'Settings' });
  await settings.getByRole('button', { name: 'Printers and calibration' }).click();
  const modes = settings.getByRole('radiogroup', { name: 'When a part is too big for its printer' });
  await modes.getByRole('radio', { name }).check();
  await expect(modes.getByRole('radio', { name })).toBeChecked();
  return settings;
}

test('the app asks whether to split a part that got too big, and a no holds until it has fitted (F-804)', async ({ page }) => {
  const { errors, outside } = await start(page);
  await expect(card(page)).toHaveCount(0);
  await lengthen(page, 486);
  await expect(card(page)).toContainText('Motor mount is too big for the Bambu Lab P1S.');
  await card(page).getByRole('button', { name: 'Not now' }).click();
  await expect(card(page)).toHaveCount(0);
  await lengthen(page, 480);
  await expect(checks(page, 'motor_mount')).toContainText('Too big for the printer');
  await expect(card(page)).toHaveCount(0);

  await lengthen(page, 100);
  await expect(checks(page, 'motor_mount')).not.toContainText('Too big for the printer');
  await lengthen(page, 486);
  // The form of the cuts takes the card's place, and leaves it as it was.
  await card(page).getByRole('button', { name: 'Choose the cuts…' }).click();
  await expect(page.getByRole('dialog', { name: 'Cuts through Motor mount' })).toBeVisible();
  await expect(card(page)).toHaveCount(0);
  await page.keyboard.press('Escape');
  await card(page).getByRole('button', { name: 'Split into pieces' }).click();
  await expect(pieces(page)).toHaveCount(3);
  await expect(card(page)).toHaveCount(0);
  // Taken back, it is not asked for again.
  await undo(page);
  await expect(pieces(page)).toHaveCount(0);
  await expect(checks(page, 'motor_mount')).toContainText('Too big for the printer');
  await expect(card(page)).toHaveCount(0);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the app splits a part by itself, and anew once a piece is too big, each as one step (F-804, AC-08)', async ({ page }) => {
  await start(page);
  const settings = await pickMode(page, 'Split it by itself');
  await settings.getByRole('button', { name: 'Close' }).click();
  await lengthen(page, 486);
  await expect(pieces(page)).toHaveCount(3);
  await expect(card(page)).toContainText('Motor mount was too big for the Bambu Lab P1S, so the app split it.');
  await expect(card(page)).toContainText('It prints in 2 pieces now.');
  await card(page).getByRole('button', { name: 'OK' }).click();
  await expect(card(page)).toHaveCount(0);

  await lengthen(page, 600);
  await expect(pieces(page)).toHaveCount(5);
  expect(await splits(page)).toEqual(['Split Motor mount, which was too big, by itself', 'Split Motor mount, which was too big, by itself']);

  // Undo takes back the new split alone, and the app leaves it at that.
  await card(page).getByRole('button', { name: 'Undo' }).click();
  await expect(pieces(page)).toHaveCount(3);
  await expect(checks(page, 'motor_mount_2')).toContainText('Too big for the printer');
  await expect(card(page)).toHaveCount(0);
  expect(await splits(page)).toHaveLength(2);

  // Once the pieces have fitted, the same size is a new case (F-804).
  await lengthen(page, 486);
  await expect(checks(page, 'motor_mount_2')).not.toContainText('Too big for the printer');
  await lengthen(page, 600);
  await expect(pieces(page)).toHaveCount(5);
  expect(await splits(page)).toHaveLength(3);
});

test('the card stands in Design alone and leaves the selection free, and the app splits where that shows (F-804)', async ({ page }) => {
  await start(page);
  await lengthen(page, 486);
  await expect(card(page)).toBeVisible();
  for (const [mode, cards] of [['Assemble', 0], ['Print prep', 0], ['Analyze', 0], ['Design', 1]] as const) {
    await page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name: mode }).click();
    await expect(card(page)).toHaveCount(cards);
  }
  // What is picked shows below the card, where its buttons can be clicked.
  const canvas = page.getByRole('main').locator('canvas');
  await canvas.click();
  const selection = page.getByRole('region', { name: 'Selection' });
  await selection.getByRole('button', { name: 'Clear the selection' }).click();
  await expect(selection).toHaveCount(0);

  const settings = await pickMode(page, 'Split it by itself');
  await page.keyboard.press('Escape');
  await expect(settings).toHaveCount(0);
  await expect(pieces(page)).toHaveCount(3);
  await page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name: 'Assemble' }).click();
  await lengthen(page, 600);
  await expect(checks(page, 'motor_mount_2')).toContainText('Too big for the printer');
  expect(await splits(page)).toHaveLength(1);
  await page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name: 'Design' }).click();
  await expect(card(page)).toContainText('so the app split it');
  await expect(pieces(page)).toHaveCount(5);
});

test('the app waits with a split until a dialog is closed, and does nothing when it is off (F-804)', async ({ page }) => {
  await start(page);
  await pickMode(page, 'Only say so');
  await lengthen(page, 486);
  await expect(checks(page, 'motor_mount')).toContainText('Too big for the printer');
  await expect(card(page)).toHaveCount(0);
  const settings = page.getByRole('dialog', { name: 'Settings' });
  await settings.getByRole('radio', { name: 'Split it by itself' }).check();
  await expect(settings.getByRole('radio', { name: 'Split it by itself' })).toBeChecked();
  expect(await splits(page)).toEqual([]);
  await settings.getByRole('button', { name: 'Close' }).click();
  await expect(pieces(page)).toHaveCount(3);
});

test('a split that the app could not make is a question with the reason (F-804)', async ({ page }) => {
  await start(page);
  const settings = await pickMode(page, 'Split it by itself');
  await settings.getByRole('button', { name: 'Close' }).click();
  // No cut leaves pieces that fit once it takes more than 16.
  await lengthen(page, 6000);
  await expect(card(page)).toContainText('Motor mount is too big for the Bambu Lab P1S.');
  await expect(card(page)).toContainText('No cut leaves pieces that fit the printer and hold together.');
  await expect(card(page)).not.toContainText('The app can cut it');
  await expect(card(page).getByRole('button', { name: 'Not now' })).toBeEnabled();
  expect(await splits(page)).toHaveLength(1);
});

for (const [what, joint] of [['cut', undefined], ['joint', 'screw_flange']] as const) test(`the app asks before new cuts take a ${what} that the user picked (F-804, F-507)`, async ({ page }) => {
  await start(page);
  await lengthen(page, 486);
  const error = await page.evaluate(async (joint) => {
    const core = window.__acwMockCore!;
    const { project } = (await core.invoke('project_snapshot')).slices;
    const input = { part: 'motor_mount', cuts: [{ id: 'c1', across: 'X', at_mm: 243, ...(joint && { joint }) }] };
    const { result } = await core.invoke('edit_call', { tool: 'split_part', input, label: 'Split', based_on: project!.revision } as never);
    return result.error;
  }, joint);
  expect(error).toBeNull();
  await expect(pieces(page).first()).toBeVisible();
  const settings = await pickMode(page, 'Split it by itself');
  await settings.getByRole('button', { name: 'Close' }).click();
  await lengthen(page, 600);
  await expect(card(page)).toContainText('A piece of Motor mount is too big for the Bambu Lab P1S now.');
  await expect(card(page)).toContainText('New cuts from the app replace the cuts and joints you picked.');
  expect(await splits(page)).toEqual(['Split']);
});
