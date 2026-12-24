import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// Changing what the parts are made for checks them again, and the Checks
// tab lists what that did (F-805): the statuses that changed, the checks
// that came out otherwise and the hole sizes that moved.

const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const panel = (page: Page) => page.getByRole('region', { name: 'Checks and history' });
const list = (page: Page) => panel(page).getByRole('group', { name: 'Target changed' });
const row = (page: Page, part: string) => list(page).locator(`li[data-part="${part}"]`);
const picker = (page: Page) => page.getByRole('dialog', { name: /made for/ });

async function openEnclosure(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/enclosure'));
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText('enclosure');
  return opened;
}

/** Changes the project's target, or a part's, in its picker. */
async function retarget(page: Page, line: string, choices: Record<string, string>): Promise<void> {
  await page.locator(line).click();
  for (const [label, choice] of Object.entries(choices)) await picker(page).getByLabel(label).selectOption(choice);
  await picker(page).getByRole('button', { name: 'Change', exact: true }).click();
  await expect(picker(page)).toHaveCount(0);
}

const OF_PROJECT = '[data-target-line="viewport"]';

test('a new nozzle checks the parts again and lists the status it changed (F-805)', async ({ page }) => {
  const { errors, outside } = await openEnclosure(page);
  // Two lines of the 0.4 mm nozzle make the lid's 1 mm wall; two of the 0.6 mm one do not.
  await page.evaluate(() => window.__acwMockCore?.wallAs('lid', 1));
  await expect(list(page)).toHaveCount(0);
  // The list shows also where the panel was minimized on its other tab.
  await panel(page).getByRole('tab', { name: 'History' }).click();
  await panel(page).getByRole('button', { name: 'Minimize checks and history' }).click();

  await retarget(page, OF_PROJECT, { Nozzle: '0.6 mm hardened steel nozzle' });
  await expect(list(page)).toBeInViewport();
  await expect(list(page)).toContainText('2 parts checked again: 1 status changed, no size moved.');
  await expect(list(page)).toContainText('0.4 mm nozzle → 0.6 mm hardened steel nozzle');
  await expect(row(page, 'lid')).toContainText('Checked → Modeled · 1 warning');
  await expect(row(page, 'lid')).toContainText('Wall 1.00 mm: Pass → Warning');
  await expect(list(page)).toContainText('Unchanged: Cover');
  // The line that opened the picker keeps the focus.
  await expect(page.locator(OF_PROJECT)).toBeFocused();

  // An edit of another kind leaves the list, and undo of the target turns it around.
  await page.getByRole('banner').getByRole('button', { name: 'Undo' }).click();
  await expect(row(page, 'lid')).toContainText('Modeled · 1 warning → Checked');
  await expect(row(page, 'lid')).toContainText('Minimum wall: Warning → Pass');

  // Closing it is the core's, and it stays closed.
  await list(page).getByRole('button', { name: 'Close' }).click();
  await expect(list(page)).toHaveCount(0);
  await expect(panel(page).getByTestId('target-change')).toBeFocused();
  expect(await page.evaluate(() => window.__acwMockCore?.calls.some((c) => c.command === 'target_change_dismiss'))).toBe(true);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('one part with a target of its own is the only one listed', async ({ page }) => {
  const { errors } = await openEnclosure(page);
  await project(page).getByRole('button', { name: 'Cover', exact: true }).click();
  await retarget(page, '[data-action="target.choose.cover"][data-target-line="tree"]', { Material: 'PLA' });
  await expect(list(page)).toContainText('1 part checked again: nothing changed.');
  await expect(list(page)).toContainText('PETG → PLA');
  await expect(list(page)).toContainText('Unchanged: Cover');
  await expect(list(page)).not.toContainText('Lid');
  expect(errors).toEqual([]);
});

test('a rebuild that a crash stopped runs again for a new target', async ({ page }) => {
  const { errors } = await openEnclosure(page);
  await page.evaluate(() => window.__acwMockCore?.crashOn('lid', 'the geometry worker crashed'));
  const lid = panel(page).getByRole('region', { name: 'Lid', exact: true });
  await expect(lid).toContainText('It runs again once the part or its target changes.');
  await retarget(page, OF_PROJECT, { Plate: 'Bambu Engineering Plate' });
  await expect(lid).not.toContainText('Not checked');
  await expect(row(page, 'lid')).toContainText('Modeled → Checked');
  expect(errors).toEqual([]);
});
