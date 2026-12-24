import { expect, test, type Page } from '@playwright/test';
import { called, open } from './app';

// The Checks tab says how each part lies on the plate and which way prints
// better, and one click lays it that way; the right-click menu lays it on
// any flat face (F-506). The mocked core scores the six sides of a box, and
// a test can make one of them worse.

const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const panel = (page: Page) => page.getByRole('region', { name: 'Checks and history' });
const part = (page: Page, id: string) => panel(page).getByRole('region', { name: called(id), exact: true });
const row = (page: Page, id = 'motor_mount') => part(page, id).locator('li[data-check="orientation"]');
const way = (page: Page, key: string) => row(page).locator(`tr[data-way="${key}"]`);
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const undo = (page: Page) => page.getByRole('banner').getByRole('button', { name: 'Undo' });

async function openProject(page: Page, name = 'gearbox') {
  const opened = await open(page);
  await page.evaluate((folder) => window.__acwMockCore?.pickFolder(folder), `/projects/${name}`);
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText(name);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  return opened;
}

const edits = (page: Page) =>
  page.evaluate(() =>
    (window.__acwMockCore?.calls ?? [])
      .filter((c) => c.command === 'edit_call')
      .map((c) => c.args as { tool: string; input: unknown; label: string })
      .map(({ tool, input, label }) => ({ tool, input, label })),
  );

/** As modeled, a ledge of the motor mount hangs over; upside down nothing does. */
async function withLedge(page: Page) {
  await page.evaluate(() =>
    window.__acwMockCore?.waysAs('motor_mount', {
      'base.start': { score: 61.2, support_score: 30, support_mm3: 1_800, overhang_deg: 90, hangs: ['base.side[front]'] },
    }),
  );
}

test('a part that prints better another way is laid down in one click, as one undo step (F-506)', async ({ page }) => {
  const { errors, outside } = await openProject(page);
  await expect(row(page)).toContainText('Print orientation');
  await expect(row(page)).toContainText('No way prints clearly better.');
  await expect(row(page).getByRole('button')).toHaveText(['Compare']);

  await withLedge(page);
  const overhang = part(page, 'motor_mount').locator('li[data-check="overhang"]');
  await expect(overhang).toHaveAttribute('data-status', 'warn');
  await expect(row(page)).toContainText(/It lies as modeled: 61 of 100 points\. It prints better on base\.end: \d+ points\./);
  await row(page).getByRole('button', { name: 'Lay it on base.end' }).click();

  await expect(row(page)).toContainText('It lies on base.end:');
  await expect(row(page)).toContainText('No way prints clearly better.');
  await expect(overhang).toHaveAttribute('data-status', 'pass');
  // The button went with the pick; its row keeps the focus.
  await expect(row(page)).toBeFocused();
  expect(await edits(page)).toEqual([
    { tool: 'set_orientation', input: { part: 'motor_mount', face: 'base.end' }, label: 'Lay Motor mount on base.end' },
  ]);
  // The other part did not move, and the model stands as it was drawn.
  await expect(row(page, 'spur_gear')).toContainText('It lies as modeled');

  await undo(page).click();
  await expect(row(page)).toContainText('It lies as modeled: 61 of 100 points.');
  await expect(overhang).toHaveAttribute('data-status', 'warn');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the ways stand side by side with their points, and each can be shown and used (F-506)', async ({ page }) => {
  const { errors } = await openProject(page);
  await withLedge(page);
  const compare = row(page).getByRole('button', { name: 'Compare' });
  await expect(compare).toHaveAttribute('aria-pressed', 'false');
  await compare.click();
  await expect(compare).toHaveAttribute('aria-pressed', 'true');
  const table = row(page).getByRole('table', { name: 'Ways to lay Motor mount on the plate' });
  await expect(table.getByRole('columnheader')).toHaveText(['Way', 'Points', 'Support', 'Strength', 'Surface', 'Hold', 'Note']);
  // The best first, and the part as it lies now among them.
  await expect(table.locator('tbody tr').first()).toHaveAttribute('data-way', 'base.end');
  await expect(way(page, 'base.start')).toContainText('as modeled');
  await expect(way(page, 'base.start')).toContainText('1.8 cm³ of support');
  await expect(way(page, 'base.start')).toContainText('In use');
  await expect(way(page, 'base.end')).toContainText('No support');

  // Show selects the face that would lie on the plate.
  await way(page, 'base.end').getByRole('button', { name: 'Show' }).click();
  await expect(page.getByRole('region', { name: 'Selection' }).getByRole('listitem')).toHaveText(['Motor mount: base.end']);

  const side = table.locator('tbody tr').nth(1);
  const key = await side.getAttribute('data-way');
  await side.getByRole('button', { name: 'Use' }).click();
  await expect(row(page)).toContainText(`It lies on ${key}:`);
  await expect(way(page, key!)).toContainText('In use');
  // The table stays open for the next try, and as modeled is a way too.
  await way(page, 'base.start').getByRole('button', { name: 'Use' }).click();
  await expect(way(page, 'base.start')).toContainText('In use');

  // The main load moves the points for strength.
  const strength = () => way(page, 'base.end').locator('td').nth(2).textContent();
  const before = await strength();
  await row(page).getByLabel('Main load of Motor mount').selectOption('Z');
  await expect.poll(strength).not.toBe(before);
  expect((await edits(page)).slice(1)).toEqual([
    { tool: 'set_orientation', input: { part: 'motor_mount', up: '+Z' }, label: 'Lay Motor mount as modeled' },
    { tool: 'set_orientation', input: { part: 'motor_mount', load: 'Z' }, label: 'Main load of Motor mount: Along Z' },
  ]);
  expect(errors).toEqual([]);
});

test('the right-click menu lays a part on the clicked face (F-506, F-120)', async ({ page }) => {
  const { errors } = await openProject(page);
  const point = await page.evaluate(() => window.__acwScene?.screenPoint([30, 0, 4]));
  await canvas(page).click({ position: { x: point![0], y: point![1] }, button: 'right' });
  await page.getByRole('menuitem', { name: 'Lay on the plate…' }).click();
  const form = page.getByRole('dialog', { name: 'Lay on the plate' });
  await expect(form.getByRole('list', { name: 'Selection' }).getByRole('listitem')).toHaveText(['Motor mount: base.end']);
  // The face says how the part lies: only the main load is left to say.
  await expect(form.getByRole('combobox')).toHaveCount(1);
  await form.getByLabel('Main load').selectOption('Along X');
  await form.getByRole('button', { name: 'Apply' }).click();
  await expect(form).toHaveCount(0);
  await expect(row(page)).toContainText('It lies on base.end:');
  await row(page).getByRole('button', { name: 'Compare' }).click();
  await expect(row(page).getByLabel('Main load of Motor mount')).toHaveValue('X');
  expect(errors).toEqual([]);
});

test('a part whose face is gone is not checked until it lies another way (F-506, F-106)', async ({ page }) => {
  const { errors } = await openProject(page, 'turned');
  const mount = part(page, 'motor_mount');
  await expect(mount).toContainText('Not checked: it cannot lie on the face it was laid on.');
  await expect(mount.locator('li[data-check="overhang"]')).toHaveCount(0);
  await expect(row(page)).toContainText('It can no longer lie on rib.end: no feature of the part makes it. Pick another way to lay it down.');
  await row(page).getByRole('button', { name: /^Lay it / }).click();
  await expect(mount.locator('li[data-check="overhang"]')).toHaveAttribute('data-status', 'pass');
  await expect(mount).not.toContainText('Not checked');
  expect(errors).toEqual([]);
});
