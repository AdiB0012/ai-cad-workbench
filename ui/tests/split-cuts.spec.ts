import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// The form that moves the cuts of a part that prints in pieces, and picks the
// joint at each (F-803, F-804, F-507; docs/architecture.md, "Split parts").
// In the mocked project `gearbox` the motor mount is made 486 mm long. The
// real core is asked in crates/acw-app/tests/split_parts.rs.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const row = (page: Page, id: string) => panel(page).locator(`li[data-part="${id}"]`);
const checks = (page: Page, id: string) => page.locator(`section.part[data-part="${id}"]`);
const form = (page: Page) => page.getByRole('dialog', { name: 'Cuts through Motor mount' });
const cut = (page: Page, n: number) => form(page).getByRole('group', { name: `Cut ${n}`, exact: true });
const handle = (page: Page, n: number) => page.getByRole('slider', { name: `Cut ${n}`, exact: true });
const sent = (page: Page) => page.evaluate(() => window.__acwMockCore?.calls.filter((c) => c.command === 'edit_call').map((c) => c.args as { tool: string; input: { cuts?: unknown[] }; label: string }).at(-1));

async function start(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(row(page, 'motor_mount')).toBeVisible();
  await page.evaluate(async () => {
    const core = window.__acwMockCore!;
    const { project } = (await core.invoke('project_snapshot')).slices;
    const input = { part: 'motor_mount', id: 'outline', set: { entities: [{ id: 'r', rect: { centre_mm: [0, 0], length_mm: 486, width_mm: 40 } }] } };
    await core.invoke('edit_call', { tool: 'set_feature', input, label: 'Lengthen', based_on: project!.revision } as never);
  });
  await expect(checks(page, 'motor_mount')).toContainText('Too big for the printer');
  return opened;
}

const choose = async (page: Page) => {
  await checks(page, 'motor_mount').getByRole('button', { name: 'Choose the cuts…' }).click();
  await expect(cut(page, 1)).toBeVisible();
};

test('the cuts the app found are moved in the view before the part is split (F-803)', async ({ page }) => {
  const { errors, outside } = await start(page);
  await choose(page);
  const place = cut(page, 1).getByRole('textbox', { name: 'Place' });
  await expect(place).toHaveValue('243');
  await expect(cut(page, 1)).toContainText('Alignment pins (×2)');
  await expect(cut(page, 1)).toContainText('picked by the app');
  await expect(form(page)).toContainText('It would print in 2 pieces.');
  await expect(page.locator('[data-plane="c1"]')).toBeVisible();

  // The handle is dragged along the part, and the pieces follow.
  const grip = handle(page, 1);
  const from = (await grip.boundingBox())!;
  const run = await page.evaluate(() => {
    const [a, b] = [[0, 0, 0], [40, 0, 0]].map((at) => window.__acwScene!.screenPoint(at as [number, number, number]));
    return [b![0] - a![0], b![1] - a![1]];
  });
  const [x, y] = [from.x + from.width / 2, from.y + from.height / 2];
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + run[0]! / 2, y + run[1]! / 2, { steps: 4 });
  await page.mouse.move(x + run[0]!, y + run[1]!, { steps: 4 });
  await page.mouse.up();
  const dragged = Number(await place.inputValue());
  expect(dragged).toBeGreaterThan(273);
  expect(dragged).toBeLessThan(293);
  await expect(form(page)).toContainText('Motor mount 1 is still too big for its printer.');
  // The arrow keys move it too.
  await grip.focus();
  await page.keyboard.press('Home');
  await expect(place).toHaveValue('0');
  await expect(form(page)).toContainText('The cut meets nothing of the part there.');
  await expect(form(page).getByRole('button', { name: 'Apply' })).toBeDisabled();
  await place.fill('253');
  await expect(grip).toHaveAttribute('aria-valuenow', '253');
  await form(page).getByRole('button', { name: 'Apply' }).click();
  await expect(form(page)).toHaveCount(0);
  expect(await sent(page)).toMatchObject({ tool: 'split_part', input: { part: 'motor_mount', cuts: [{ id: 'c1', across: 'X', at_mm: 253 }] }, label: 'Split Motor mount into pieces' });
  await expect(panel(page).locator('li.piece')).toHaveCount(3);
  await expect(page.locator('[data-plane]')).toHaveCount(0);

  // One undo takes all of it back.
  await page.getByRole('banner').getByRole('button', { name: 'Undo' }).click();
  await expect(panel(page).locator('li.piece')).toHaveCount(0);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a split part gets another cut and another joint, picked from pictures (F-507)', async ({ page }) => {
  await start(page);
  await checks(page, 'motor_mount').getByRole('button', { name: 'Split into pieces' }).click();
  await row(page, 'motor_mount').getByRole('button', { name: 'Motor mount', exact: true }).click();
  await row(page, 'motor_mount').getByRole('button', { name: 'Cuts and joints…' }).click();
  await cut(page, 1).getByRole('button', { name: 'Joint…' }).click();
  const picker = page.getByRole('dialog', { name: 'Pick the joint at cut 1' });
  await expect(picker).toContainText('Motor mount 1');
  await expect(picker).toContainText('Motor mount 2');
  // What stands there now is picked, and only the form's own fields show.
  await expect(picker.getByRole('radio', { name: /^Alignment pins/ })).toBeChecked();
  await expect(picker.getByRole('button', { name: 'Let the app pick' })).toHaveCount(0);
  await expect(picker.getByLabel('Fit', { exact: true })).toHaveCount(0);
  await picker.getByRole('radio', { name: /^Screw flange/ }).check({ force: true });
  await picker.getByLabel('Screw', { exact: true }).fill('M4');
  await picker.getByRole('button', { name: 'Use this joint' }).click();
  await expect(picker).toHaveCount(0);
  await expect(cut(page, 1)).toContainText('Screw flange (×2)');
  await expect(cut(page, 1)).not.toContainText('picked by the app');

  await form(page).getByRole('button', { name: 'Add a cut' }).click();
  await expect(cut(page, 2).getByRole('textbox', { name: 'Place' })).not.toHaveValue('');
  await expect(form(page)).toContainText('It would print in 3 pieces.');
  await form(page).getByRole('button', { name: 'Apply' }).click();
  await expect(form(page)).toHaveCount(0);
  const last = await sent(page);
  expect(last).toMatchObject({ label: 'Change the cuts of Motor mount' });
  expect(last?.input.cuts).toMatchObject([{ id: 'c1', joint: 'screw_flange', screw: 'M4' }, { id: 'c2' }]);

  // It opens with what the part has now, and the app picks again where it is asked to.
  await row(page, 'motor_mount').getByRole('button', { name: 'Cuts and joints…' }).click();
  await expect(cut(page, 1)).toContainText('Screw flange (×2)');
  await cut(page, 1).getByRole('button', { name: 'Joint…' }).click();
  await page.getByRole('button', { name: 'Let the app pick' }).click();
  await expect(cut(page, 1)).toContainText('Alignment pins (×2)');
  await form(page).getByRole('button', { name: 'Remove cut 2' }).click();
  await expect(cut(page, 2)).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(form(page)).toHaveCount(0);
  // Three pieces, and pins at the second cut alone.
  await expect(panel(page).locator('li.piece')).toHaveCount(4);
});
