import { expect, test, type Page } from '@playwright/test';
import { MOCK_FILES } from '../src/lib/core/mock-imports';
import type { PickedFile } from '../src/lib/core/types';
import { called, open, steps } from './app';

// A part the user drew and buys, such as a steel rod (F-404): the checks
// stop, it leaves the prints for the shopping list, and it can be taken back.
// Each way there is one click: Checks, the "made for" line, a right-click.

const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const panel = (page: Page) => page.getByRole('region', { name: 'Checks and history' });
const checked = (page: Page, id: string) => panel(page).getByRole('region', { name: called(id), exact: true });
const modelLine = (page: Page) => page.locator('[data-target-line="viewport"]');
const buy = (page: Page) => panel(page).getByRole('button', { name: 'I buy this part' });

/** The gearbox, whose motor mount hangs over and has an island. */
async function openGearbox(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore!.invoke('project_open', { folder: '/projects/gearbox' }));
  await expect(page.getByRole('banner')).toContainText('gearbox');
  await page.evaluate(() =>
    window.__acwMockCore!.checkAs('motor_mount', [{ check: 'overhang', status: 'warn', angle_deg: 90, limit_deg: 45, faces: ['base.side[front]'] }]),
  );
  await expect(checked(page, 'motor_mount').locator('li[data-check="overhang"]')).toHaveAttribute('data-status', 'warn');
  return opened;
}

/** The newest step of the History tab. */
async function lastStep(page: Page) {
  await page.getByRole('tab', { name: 'History', exact: true }).click();
  return steps(page).first();
}

const sent = (page: Page) => page.evaluate(() => window.__acwMockCore!.calls.filter((c) => c.command === 'edit_call').map((c) => (c.args as { input?: unknown }).input));

test('one click in Checks ends the warnings of a part that is bought, and puts it on the shopping list', async ({ page }) => {
  const { errors, outside } = await openGearbox(page);
  // A part that passes all of its checks needs no such button.
  await expect(buy(page)).toHaveCount(1);
  await buy(page).click();
  await expect(checked(page, 'motor_mount')).toHaveCount(0);
  await expect(checked(page, 'spur_gear')).toBeVisible();
  expect(await sent(page)).toEqual([{ part: 'motor_mount', bought: true }]);
  await expect(await lastStep(page)).toContainText('Motor mount is bought, not printed');

  await page.getByRole('tab', { name: 'Shopping list' }).click();
  const list = (name: string) => page.getByRole('table', { name }).locator('tbody').getByRole('rowheader');
  await expect(list('Printed parts')).toHaveText([/^Spur gear/]);
  await expect(list('Components').filter({ hasText: 'Motor mount' })).toHaveCount(1);
  // The row selects the part, as one of a printed part does.
  await list('Components').getByRole('button', { name: 'Motor mount' }).click();
  await expect(page.getByRole('region', { name: 'Selection' }).getByRole('listitem')).toHaveText(['Motor mount (the whole part)']);
  await expect(modelLine(page)).toHaveText('Motor mount: bought, not printed');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the "made for" line says that a part is bought, and its picker prints it again', async ({ page }) => {
  const { errors } = await openGearbox(page);
  const line = project(page).locator('[data-action="target.choose.motor_mount"]');
  const picker = page.getByRole('dialog', { name: /made for/ });
  const bought = picker.getByRole('checkbox', { name: /^Bought, not printed/ });
  const change = picker.getByRole('button', { name: 'Change', exact: true });
  await line.click();
  await expect(bought).not.toBeChecked();
  await expect(change).toBeDisabled();
  await bought.check();
  // Nothing else is left to choose for it.
  await expect(picker.getByLabel('Material')).toHaveCount(0);
  await change.click();
  await expect(picker).toHaveCount(0);
  await expect(line).toHaveText('Bought, not printed');

  // Back to a print, and in PETG with the same click.
  await line.click();
  await expect(bought).toBeChecked();
  await expect(change).toBeDisabled();
  await bought.uncheck();
  await expect(change).toBeEnabled();
  await picker.getByLabel('Material').selectOption('PETG');
  await change.click();
  await expect(line).toContainText('PETG');
  await expect(checked(page, 'motor_mount')).toContainText('PETG');
  expect((await sent(page)).at(-1)).toMatchObject({ part: 'motor_mount', bought: false, material: 'petg' });
  expect(errors).toEqual([]);
});

test('a right-click on a part has the switch', async ({ page }) => {
  const { errors } = await openGearbox(page);
  const row = project(page).locator('[data-action="selection.part.motor_mount"]');
  const entry = page.getByRole('menu').locator('[data-action="part.buy.motor_mount"]');
  await row.click({ button: 'right' });
  await entry.click();
  await expect(await lastStep(page)).toContainText('Motor mount is bought, not printed');
  await page.evaluate(() => window.__acwMockCore!.invoke('selection_set', { target: { part: { part: 'motor_mount' } }, add: false }));
  await expect(modelLine(page)).toHaveText('Motor mount: bought, not printed');
  await row.click({ button: 'right' });
  await entry.click();
  await expect(await lastStep(page)).toContainText('Motor mount is printed again');
  await page.getByRole('tab', { name: /^Checks/ }).click();
  await expect(checked(page, 'motor_mount')).toBeVisible();
  expect(errors).toEqual([]);
});

test('a part that is bought takes the outlines of a drawing like any other', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await buy(page).click();
  await expect(checked(page, 'motor_mount')).toHaveCount(0);
  await page.evaluate((badge) => window.__acwMockCore!.pickImport(badge), structuredClone(MOCK_FILES.badge) as unknown as PickedFile);
  await page.getByRole('toolbar', { name: 'Design tools' }).getByRole('button', { name: 'Import', exact: true }).click();
  const into = page.getByRole('dialog', { name: 'Import outlines', exact: true }).getByLabel('Part');
  await into.selectOption('Motor mount');
  await expect(into).toHaveValue('motor_mount');
  expect(errors).toEqual([]);
});

test('the entry of the plan says that its part is bought', async ({ page }) => {
  const { errors } = await open(page);
  await page.evaluate(() => window.__acwMockCore!.invoke('project_open', { folder: '/projects/planned-car' }));
  const plan = page.getByRole('main', { name: 'Project plan', exact: true });
  await expect(plan).toBeVisible();
  const mode = (name: 'Plan' | 'Workspace') => page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name, exact: true }).click();
  await mode('Workspace');
  await project(page).locator('[data-action="selection.part.chassis"]').click({ button: 'right' });
  await page.getByRole('menu').locator('[data-action="part.buy.chassis"]').click();
  await mode('Plan');
  await plan.getByRole('button', { name: 'Edit plan' }).click();
  const chassis = plan.locator('[data-entry="chassis"]');
  await expect(chassis).toContainText('Bought');
  expect(errors).toEqual([]);
});
