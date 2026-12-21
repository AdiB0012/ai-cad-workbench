import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// Settings > Materials (F-502): the built-in materials show their values
// and where each comes from; the user edits a value, adds a copy, restores
// the built-in values and deletes a material of their own. The core
// decides which values still cite a source.

const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings' });
const list = (page: Page) => settings(page).getByRole('list', { name: 'Materials' });
const form = (page: Page) => settings(page).getByRole('group').first();

async function materials(page: Page) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await settings(page).getByRole('navigation').getByRole('button', { name: 'Materials' }).click();
  await expect(settings(page).getByRole('heading', { level: 3 })).toHaveText('Materials');
}

test('the built-in materials show their values and sources', async ({ page }) => {
  const { errors, outside } = await open(page);
  await materials(page);
  await expect(list(page).getByRole('button')).toHaveText(['PLA', 'PETG', 'ASA', 'ABS', 'PA', 'PA-CF', 'TPU']);
  await expect(list(page).getByRole('button', { name: 'PLA' })).toHaveAttribute('aria-pressed', 'true');

  await expect(form(page).getByRole('heading', { level: 4 })).toHaveText('PLA');
  await expect(form(page)).toContainText('Built-in');
  await expect(form(page).getByLabel('Name')).toHaveValue('PLA');
  await expect(form(page).getByLabel('Based on')).toHaveValue('Bambu PLA Basic');
  await expect(form(page).getByLabel('Value')).toHaveValue('1.24');
  await expect(form(page).getByLabel('Along the layers (X-Y)')).toHaveValue('35');
  await expect(form(page).getByLabel('Heat deflection', { exact: true })).toHaveValue('57');
  await expect(form(page).getByLabel('Load')).toHaveValue('0.45');
  await expect(form(page).getByLabel('Perimeters')).toHaveValue('2');
  await expect(form(page)).toContainText('Source: Bambu PLA Basic Technical Data Sheet V3.0');
  await expect(form(page)).toContainText('https://help.prusa3d.com/article/modeling-with-3d-printing-in-mind_164135');
  // PLA has no published shrinkage.
  await expect(form(page).getByRole('checkbox', { name: 'Shrinkage known' })).not.toBeChecked();
  await expect(form(page)).toContainText('Not known. A check that needs it says so and never guesses.');
  await expect(form(page)).not.toContainText('Entered by you');
  await expect(form(page).getByRole('button', { name: 'Save' })).toBeDisabled();
  await expect(form(page).getByRole('button', { name: 'Restore', exact: true })).toHaveCount(0);

  // ABS carries Prusa's shrinkage; TPU has no heat limit.
  await list(page).getByRole('button', { name: 'ABS' }).click();
  await expect(form(page).getByLabel('From')).toHaveValue('1');
  await expect(form(page).getByLabel('To')).toHaveValue('2');
  await expect(form(page)).toContainText('https://help.prusa3d.com/article/abs_2058');
  await list(page).getByRole('button', { name: 'TPU' }).click();
  await expect(form(page).getByRole('checkbox', { name: 'Heat deflection temperature known' })).not.toBeChecked();
  expect(errors).toEqual([]);
  // A source is text: nothing loads from it.
  expect(outside).toEqual([]);
});

test('an edited value is the user’s own until the built-in values come back', async ({ page }) => {
  const { errors } = await open(page);
  await materials(page);
  await list(page).getByRole('button', { name: 'PETG' }).click();
  const density = form(page).getByLabel('Value');
  // A comma counts as the decimal point.
  await density.fill('1,27');
  await form(page).getByRole('checkbox', { name: 'Shrinkage known' }).check();
  await form(page).getByLabel('From').fill('0.3');
  await form(page).getByLabel('To').fill('0.6');
  await form(page).getByRole('button', { name: 'Save' }).click();

  await expect(form(page)).toContainText('Edited');
  await expect(list(page).locator('li', { hasText: 'PETG' })).toContainText('Edited');
  await expect(density).toHaveValue('1.27');
  await expect(form(page).getByText('Entered by you')).toHaveCount(2);
  await expect(form(page).getByRole('button', { name: 'Save' })).toBeDisabled();
  const sent = await page.evaluate(() =>
    window.__acwMockCore?.calls.filter((c) => c.command === 'materials_save').map((c) => c.args),
  );
  expect(sent).toEqual([
    {
      id: 'petg',
      values: expect.objectContaining({ density_g_per_cm3: 1.27, shrinkage: { min_pct: 0.3, max_pct: 0.6 } }),
    },
  ]);

  // Restoring asks first.
  await form(page).getByRole('button', { name: 'Restore', exact: true }).click();
  const ask = form(page).getByRole('group', { name: /Remove your edit of PETG/ });
  await ask.getByRole('button', { name: 'Cancel' }).click();
  await expect(ask).toHaveCount(0);
  await expect(form(page)).toContainText('Edited');
  await form(page).getByRole('button', { name: 'Restore', exact: true }).click();
  await ask.getByRole('button', { name: 'Restore', exact: true }).click();
  await expect(form(page)).toContainText('Built-in');
  await expect(density).toHaveValue('1.25');
  await expect(form(page).getByText('Entered by you')).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('a copy becomes the user’s material, and only the user’s can be deleted', async ({ page }) => {
  const { errors } = await open(page);
  await materials(page);
  await list(page).getByRole('button', { name: 'ASA' }).click();
  await expect(form(page).getByRole('button', { name: 'Delete' })).toHaveCount(0);
  await expect(form(page)).not.toContainText('Holes and fits use');
  await form(page).getByRole('button', { name: 'Add a copy' }).click();

  await expect(list(page).getByRole('button')).toHaveText([
    'PLA',
    'PETG',
    'ASA',
    'ABS',
    'PA',
    'PA-CF',
    'TPU',
    'ASA (copy)',
  ]);
  await expect(list(page).getByRole('button', { name: 'ASA (copy)' })).toHaveAttribute('aria-pressed', 'true');
  await expect(form(page)).toContainText('Yours');
  // The copied values keep their sources.
  await expect(form(page)).not.toContainText('Entered by you');
  // It builds with the fit tables of the material it was copied from.
  const fits = 'Holes and fits use the fit tables of ASA, the built-in material this one was copied from.';
  await expect(form(page).getByText(fits)).toBeVisible();

  // Naming another filament makes every value the user's own.
  await form(page).getByLabel('Name').fill('Hochtemperatur-ASA');
  await form(page).getByLabel('Based on').fill('Own blend');
  await form(page).getByLabel('Based on').press('Enter');
  await expect(form(page).getByRole('heading', { level: 4 })).toHaveText('Hochtemperatur-ASA');
  await expect(form(page).getByText('Entered by you')).toHaveCount(4);
  await expect(list(page).getByRole('button', { name: 'Hochtemperatur-ASA', exact: true })).toBeVisible();
  // Another filament changes the values, not the fit tables.
  await expect(form(page).getByText(fits)).toBeVisible();

  // A copy of the copy keeps the built-in material's fit tables.
  await form(page).getByRole('button', { name: 'Add a copy' }).click();
  await expect(form(page).getByRole('heading', { level: 4 })).toHaveText('Hochtemperatur-ASA (copy)');
  await expect(form(page).getByText(fits)).toBeVisible();
  await form(page).getByRole('button', { name: 'Delete' }).click();
  await form(page)
    .getByRole('group', { name: /Delete Hochtemperatur-ASA \(copy\)\?/ })
    .getByRole('button', { name: 'Delete' })
    .click();
  await list(page).getByRole('button', { name: 'Hochtemperatur-ASA', exact: true }).click();

  // A value the rules refuse is refused with the core's reason.
  await form(page).getByLabel('Perimeters').fill('0');
  await form(page).getByRole('button', { name: 'Save' }).click();
  await expect(form(page).getByRole('alert')).toContainText('A value breaks a rule for materials.');
  await expect(form(page).getByRole('alert')).toContainText('min_wall.perimeters 0 must be from 1 to 20');
  await form(page).getByLabel('Perimeters').fill('2.5');
  await expect(form(page).getByText('Perimeters are a whole number.')).toBeVisible();
  await expect(form(page).getByRole('button', { name: 'Save' })).toBeDisabled();
  await form(page).getByLabel('Perimeters').fill('2');

  await form(page).getByRole('button', { name: 'Delete' }).click();
  const ask = form(page).getByRole('group', { name: /Delete Hochtemperatur-ASA\?/ });
  await ask.getByRole('button', { name: 'Delete' }).click();
  await expect(list(page).getByRole('button')).toHaveCount(7);
  await expect(list(page).getByRole('button', { name: 'PLA' })).toHaveAttribute('aria-pressed', 'true');
  const added = await page.evaluate(() =>
    window.__acwMockCore?.calls.filter((c) => c.command === 'materials_add').map((c) => c.args),
  );
  expect(added).toEqual([
    { from: 'asa', name: 'ASA (copy)' },
    { from: 'user-asa-copy', name: 'Hochtemperatur-ASA (copy)' },
  ]);
  expect(errors).toEqual([]);
});

test('without the library the built-in materials show and edits are off', async ({ page }) => {
  const { errors } = await open(page);
  await page.evaluate(() =>
    window.__acwMockCore?.closeLibrary({ code: 'library', detail: 'library.sqlite3: file is not a database' }),
  );
  await materials(page);
  await expect(settings(page).getByRole('alert').first()).toContainText('file is not a database');
  await expect(list(page).getByRole('button')).toHaveCount(7);
  await expect(form(page).getByLabel('Value')).toBeDisabled();
  await expect(form(page).getByRole('button', { name: 'Add a copy' })).toBeDisabled();
  expect(errors).toEqual([]);
});

test('the materials speak German', async ({ page }) => {
  await open(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await settings(page).getByRole('button', { name: 'Deutsch' }).click();
  await page.getByRole('dialog', { name: 'Einstellungen' }).getByRole('button', { name: 'Materialien' }).click();
  const dialog = page.getByRole('dialog', { name: 'Einstellungen' });
  await expect(dialog.getByLabel('Basiert auf')).toHaveValue('Bambu PLA Basic');
  await expect(dialog).toContainText('Quelle: Bambu PLA Basic Technical Data Sheet V3.0');
  await expect(dialog.getByRole('button', { name: 'Kopie hinzufügen' })).toBeEnabled();
  // A built-in material builds with its own fit tables, so no line names another.
  await expect(dialog).not.toContainText('Passungstabellen von');
  await dialog.getByRole('button', { name: 'Kopie hinzufügen' }).click();
  await expect(dialog).toContainText(
    'Bohrungen und Passungen nutzen die Passungstabellen von PLA, dem eingebauten Material, von dem dieses kopiert wurde.',
  );
});
