import { expect, test, type Locator, type Page } from '@playwright/test';
import { open, said, steps } from './app';

// The Versions tab (F-114, F-209): versions the user keeps and the app keeps
// by itself, the comparison with one, going back to it, and the variants.
// The mocked core keeps them in memory; crates/acw-app/tests/kept_versions.rs
// does the same with the files of a real project.

test.use({ timezoneId: 'UTC' });

const bottom = (page: Page) => page.getByRole('region', { name: 'Checks and history' });
const table = (page: Page) => bottom(page).getByRole('table', { name: 'Kept versions, newest first' });
const rows = (page: Page) => table(page).locator('tbody').getByRole('row');
const names = (page: Page): Locator => table(page).getByRole('rowheader');
const card = (page: Page) => page.getByRole('region', { name: 'Comparison with a kept version' });
const variants = (page: Page) => bottom(page).getByRole('group', { name: 'Variant' });
const ghost = (page: Page) => page.locator('[data-ghost]');

async function openVersions(page: Page, name = 'workshop', { roomy = true } = {}) {
  await page.clock.setFixedTime('2026-12-22T12:00:00Z');
  const opened = await open(page);
  await openProject(page, name);
  await page.getByRole('tab', { name: 'Versions' }).click();
  if (roomy) {
    await page.getByRole('separator', { name: 'Resize checks and history' }).focus();
    for (let i = 0; i < 4; i += 1) await page.keyboard.press('Shift+ArrowUp');
  }
  return opened;
}

async function openProject(page: Page, name: string) {
  await page.evaluate((folder) => window.__acwMockCore!.invoke('project_open', { folder }), `/projects/${name}`);
  await expect(page.getByRole('banner')).toContainText(name);
}

const edit = (page: Page, tool: string, input: unknown, label: string) =>
  page.evaluate(
    ([name, args, words]) => {
      const core = window.__acwMockCore!;
      return core
        .invoke('project_snapshot')
        .then(({ slices }) => core.invoke('edit_call', { tool: name as string, input: args, label: words as string, based_on: slices.project!.revision }))
        .then(({ result }) => result);
    },
    [tool, input, label] as const,
  );

/** What the parameter `name` is now. */
const value = (page: Page, name: string) =>
  page.evaluate(
    (wanted) => window.__acwMockCore!.invoke('project_snapshot').then(({ slices }) => slices.parameters.find((p) => p.name === wanted)?.expression),
    name,
  );

/** The code the core refuses `command` with. */
const refused = (page: Page, command: string, args?: unknown) =>
  page.evaluate(
    ([name, given]) =>
      window
        .__acwMockCore!.invoke(name as 'edit_undo', given as never)
        .then(() => null)
        .catch((failure: { code: string }) => failure.code),
    [command, args] as const,
  );

async function keep(page: Page, name: string) {
  await bottom(page).getByRole('button', { name: 'Keep this version…' }).click();
  await page.keyboard.type(name);
  await page.keyboard.press('Enter');
  await expect(bottom(page).getByRole('textbox')).toHaveCount(0);
}

async function start(page: Page, name: string) {
  await bottom(page).getByRole('button', { name: 'Start a variant…' }).first().click();
  await page.keyboard.type(name);
  await page.keyboard.press('Enter');
  await expect(bottom(page).getByRole('textbox')).toHaveCount(0);
}

const compare = (page: Page, row: number) => rows(page).nth(row).getByRole('button', { name: 'Compare' }).click();

test('a version is kept under a name, compared with the project, and gone back to in one undo step', async ({ page }) => {
  const { errors, outside } = await openVersions(page);
  await expect(bottom(page)).toContainText('No versions yet.');
  const before = await value(page, 'base_t');

  const keepNow = bottom(page).getByRole('button', { name: 'Keep', exact: true });
  await bottom(page).getByRole('button', { name: 'Keep this version…' }).click();
  await expect(bottom(page).getByRole('textbox', { name: 'Name of this version' })).toBeFocused();
  await expect(keepNow).toBeDisabled();
  await page.keyboard.type('Thin base');
  await keepNow.click();
  await expect(names(page)).toHaveText([/^\s*Thin base\s+as it is now\s*$/]);
  // Nothing to compare while the project is as the version has it.
  await expect(rows(page).first().getByRole('button', { name: 'Compare' })).toBeDisabled();

  await edit(page, 'set_parameter', { name: 'base_t', value: '6 mm' }, 'Set base_t = 6 mm');
  await expect(names(page)).toHaveText([/^\s*Thin base\s*$/]);
  await compare(page, 0);
  await expect(card(page)).toBeFocused();
  await expect(card(page)).toContainText('Compared with “Thin base”');
  await expect(card(page)).toContainText('base_t');
  await expect(card(page)).toContainText('6.00 mm');
  await expect(card(page)).toContainText('Motor mount');
  await expect(ghost(page)).not.toHaveAttribute('data-ghost', '0');
  await expect(page.getByText('Kept version “Thin base”')).toBeVisible();
  // The card leaves the list free, so that another version can be compared.
  const below = (await bottom(page).boundingBox())!;
  const over = (await card(page).boundingBox())!;
  expect(over.y + over.height).toBeLessThanOrEqual(below.y);
  // Looking changes nothing.
  expect(await value(page, 'base_t')).toBe('6 mm');

  await card(page).getByRole('button', { name: 'Go back to this version' }).click();
  await expect(card(page)).toHaveCount(0);
  await expect.poll(() => value(page, 'base_t')).toBe(before);
  await expect(ghost(page)).toHaveAttribute('data-ghost', '0');
  // What it took the place of is kept, so nothing is lost (F-209).
  await expect(names(page)).toHaveText([/^\s*Before going back to a version\s*$/, /^\s*Thin base\s+as it is now\s*$/]);

  await page.getByRole('tab', { name: 'History' }).click();
  await expect(steps(page)).toHaveText(['Go back to “Thin base”', 'Set base_t = 6 mm', 'Kept the version “Thin base”']);
  await page.keyboard.press('Control+z');
  await expect.poll(() => value(page, 'base_t')).toBe('6 mm');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('while a version is compared nothing else changes the project, and Close gives everything back', async ({ page }) => {
  const { errors } = await openVersions(page);
  await keep(page, 'Thin base');
  await edit(page, 'set_parameter', { name: 'base_t', value: '6 mm' }, 'Set base_t = 6 mm');
  await compare(page, 0);
  await expect(card(page)).toBeVisible();

  await expect(bottom(page).getByRole('button', { name: 'Start a variant…' }).first()).toBeDisabled();
  await expect(page.getByText('Locked while a kept version is compared.')).toBeVisible();
  expect(await refused(page, 'edit_undo', { based_on: 1 })).toBe('version_waiting');
  // A version may still be kept: that changes nothing in the project.
  await keep(page, 'Thick base');
  await expect(names(page)).toHaveText([/Thick base/, /Thin base/]);

  const { slices } = await page.evaluate(() => window.__acwMockCore!.invoke('project_snapshot'));
  const change = { tool: 'set_parameter', input: { name: 'base_t', value: '7 mm' }, label: 'Set base_t = 7 mm', based_on: slices.project!.revision };
  expect(await refused(page, 'edit_call', change)).toBe('version_waiting');
  expect(await value(page, 'base_t')).toBe('6 mm');
  await card(page).getByRole('button', { name: 'Close', exact: true }).last().click();
  await expect(card(page)).toHaveCount(0);
  await expect(rows(page).nth(1).getByRole('button', { name: 'Compare' })).toBeFocused();
  await expect(page.getByText('Locked while a kept version is compared.')).toHaveCount(0);
  expect(await value(page, 'base_t')).toBe('6 mm');
  expect(errors).toEqual([]);
});

test('two variants are made and compared, one is kept, and the other goes', async ({ page }) => {
  const { errors } = await openVersions(page);
  await expect(page.getByRole('banner').locator('[data-action="variant.current"]')).toHaveCount(0);
  await start(page, 'Long nose');
  await expect(variants(page).getByRole('button', { pressed: true })).toHaveText('Long nose');
  await expect(page.getByRole('banner').getByRole('button', { name: 'Long nose' })).toBeVisible();
  await edit(page, 'set_parameter', { name: 'base_t', value: '8 mm' }, 'Set base_t = 8 mm');

  // No two variants share a name, and none is called as the original.
  await bottom(page).getByRole('button', { name: 'Start a variant…' }).first().click();
  const field = bottom(page).getByRole('textbox', { name: 'Name of the new variant' });
  const startNow = bottom(page).getByRole('button', { name: 'Start', exact: true });
  for (const name of ['long nose', 'Original']) {
    await field.fill(name);
    await expect(bottom(page)).toContainText(`There is a variant called “${name}” already.`);
    await expect(startNow).toBeDisabled();
  }
  await field.fill('Short nose');
  await startNow.click();
  await expect(variants(page).getByRole('button', { pressed: true })).toHaveText('Short nose');
  await edit(page, 'set_parameter', { name: 'base_t', value: '3 mm' }, 'Set base_t = 3 mm');

  // Each keeps its own design.
  await variants(page).getByRole('button', { name: 'Long nose', exact: true }).click();
  await expect.poll(() => value(page, 'base_t')).toBe('8 mm');
  await compare(page, 0);
  await expect(card(page)).toContainText('3.00 mm');
  await card(page).getByRole('button', { name: 'Go back to this version' }).click();
  await expect.poll(() => value(page, 'base_t')).toBe('3 mm');
  // Going back never changes which variant is open.
  await expect(variants(page).getByRole('button', { pressed: true })).toHaveText('Long nose');

  // The version a variant is in cannot go before the variant does.
  const held = rows(page).filter({ hasText: 'Short nose' }).first();
  await expect(held.getByRole('button', { name: /Delete the version/ })).toBeDisabled();
  await variants(page).getByRole('button', { name: 'Remove the variant “Short nose”' }).click();
  await expect(variants(page).getByRole('button', { name: 'Short nose', exact: true })).toHaveCount(0);
  await expect(held).toBeVisible();

  await variants(page).getByRole('button', { name: 'Rename the variant “Long nose”…' }).click();
  await expect(bottom(page).getByRole('textbox')).toHaveValue('Long nose');
  await page.keyboard.type('Final nose');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('banner').getByRole('button', { name: 'Final nose' })).toBeVisible();
  // Undo brings back the name, and then the variant that was removed.
  await page.getByRole('banner').click({ position: { x: 5, y: 5 } });
  await page.keyboard.press('Control+z');
  await expect(variants(page).getByRole('button', { pressed: true })).toHaveText('Long nose');
  await page.keyboard.press('Control+z');
  await expect(variants(page).getByRole('button', { name: 'Short nose', exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test('what is printed is kept by itself, and names the part', async ({ page }) => {
  const { errors } = await openVersions(page);
  await edit(page, 'record_print', { part: 'motor_mount', result: 'ok' }, 'Mark Motor mount as printed');
  await expect(names(page)).toHaveText([/^\s*Printed: Motor mount\s+as it is now\s*$/]);
  // Another print of the same design needs no second version.
  await edit(page, 'record_print', { part: 'spur_gear', result: 'ok' }, 'Mark Spur gear as printed');
  await expect(names(page)).toHaveText([/Printed: Motor mount, Spur gear/]);

  // A name of the user's stands before what was printed.
  await rows(page).first().getByRole('button', { name: /^Rename/ }).click();
  await expect(bottom(page).getByRole('textbox')).toHaveValue('');
  await page.keyboard.type('First prints');
  await page.keyboard.press('Enter');
  await expect(names(page)).toHaveText([/First prints\s+Printed: Motor mount, Spur gear/]);

  // Deleting asks first, and says that the design of a print goes with it.
  await rows(page).first().getByRole('button', { name: 'Delete the version “First prints”' }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('Delete the version “First prints”?');
  await expect(dialog).toContainText('Something was printed from this version.');
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(names(page)).toHaveCount(1);
  await rows(page).first().getByRole('button', { name: 'Delete the version “First prints”' }).click();
  await dialog.getByRole('button', { name: 'Delete' }).click();
  await expect(names(page)).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('a folder that takes no version leaves the project as it is, and a print counts all the same', async ({ page }) => {
  await openVersions(page);
  await page.evaluate(() => window.__acwMockCore!.fullFolder(true));
  await bottom(page).getByRole('button', { name: 'Keep this version…' }).click();
  await page.keyboard.type('Thin base');
  await page.keyboard.press('Enter');
  await expect(page.getByText('The version could not be kept').first()).toBeVisible();
  // What was typed is still there for another try.
  await expect(bottom(page).getByRole('textbox')).toHaveValue('Thin base');
  await page.evaluate(() => window.__acwMockCore!.fullFolder(false));
  await page.keyboard.press('Enter');
  await expect(names(page)).toHaveText([/Thin base/]);

  await edit(page, 'set_parameter', { name: 'base_t', value: '6 mm' }, 'Set base_t = 6 mm');
  await page.evaluate(() => window.__acwMockCore!.fullFolder(true));
  const printed = await edit(page, 'record_print', { part: 'motor_mount', result: 'ok' }, 'Mark Motor mount as printed');
  expect(printed).toMatchObject({ ok: true, warnings: [{ code: 'VERSION_NOT_KEPT' }] });
  await expect(names(page)).toHaveCount(1);
});

test('a version nobody can read says so and offers nothing that needs it', async ({ page }) => {
  await openVersions(page);
  await keep(page, '<b>Thin</b> base');
  // A name shows as text, never as HTML (F-810).
  await expect(names(page)).toContainText(['<b>Thin</b> base']);
  const id = await rows(page).first().getAttribute('data-version');
  await page.evaluate((version) => window.__acwMockCore!.breakVersion(version!, 'line 3: expected a value'), id);
  await expect(names(page)).toHaveText([/Version that cannot be read\s+cannot be opened/]);
  for (const name of ['Compare', 'Start a variant…', /^Rename/]) await expect(rows(page).first().getByRole('button', { name })).toBeDisabled();
  await expect(rows(page).first().getByRole('button', { name: /^Delete/ })).toBeEnabled();
});

test('the versions belong to their project, and the tab reads in German', async ({ page }) => {
  const { errors } = await openVersions(page);
  await keep(page, 'Thin base');
  await bottom(page).getByRole('button', { name: 'Keep this version…' }).click();
  await openProject(page, 'gearbox');
  await expect(bottom(page)).toContainText('No versions yet.');
  // The open form was about the other project.
  await expect(bottom(page).getByRole('textbox')).toHaveCount(0);

  await page.keyboard.press('Control+k');
  await page.keyboard.type('Deutsch');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('tab', { name: 'Versionen' })).toBeVisible();
  await expect(page.getByRole('tab', { name: 'Versionen' })).toHaveAttribute('aria-selected', 'true');
  expect(errors).toEqual([]);
});

test('the kept version stands in the history until it is deleted, and its entry leads to it', async ({ page }) => {
  await openVersions(page);
  await keep(page, 'Thin base');
  await page.getByRole('tab', { name: 'History' }).click();
  const entry = said(bottom(page).getByRole('list', { name: 'Steps, newest first' }).getByRole('listitem'));
  await expect(entry).toHaveText(['Kept the version “Thin base”']);
  await entry.first().click();
  await expect(names(page)).toHaveText([/Thin base/]);
  await rows(page).first().getByRole('button', { name: /^Delete/ }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Delete' }).click();
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(bottom(page).getByRole('list', { name: 'Steps, newest first' })).toContainText('deleted');
});
