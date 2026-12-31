import { expect, test, type Locator, type Page } from '@playwright/test';
import { open } from './app';

// Settings > Materials (F-502): the built-in materials show their values
// and where each comes from; the user edits a value, adds a copy, restores
// the built-in values and deletes a material of their own. The core
// decides which values still cite a source. The form looks as the other
// forms do, shows its texts whole and leaves the list in view (ACW-222).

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

  // Restoring asks first, in sight also in a small window.
  await page.setViewportSize({ width: 1024, height: 640 });
  await form(page).getByRole('button', { name: 'Restore', exact: true }).click();
  const ask = form(page).getByRole('group', { name: /Remove your edit of PETG/ });
  await expect(ask).toBeInViewport({ ratio: 0.95 });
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
  await expect(form(page)).not.toContainText('Fit tables:');
  await form(page).getByRole('button', { name: 'Add a copy' }).click();

  await expect(list(page).getByRole('button')).toHaveText([
    'PLA',
    'PETG',
    'ASA',
    'ABS',
    'PA',
    'PA-CF',
    'TPU',
    'ASA (copy) Yours',
  ]);
  await expect(list(page).getByRole('button', { name: 'ASA (copy)' })).toHaveAttribute('aria-pressed', 'true');
  await expect(form(page)).toContainText('Yours');
  // The copied values keep their sources.
  await expect(form(page)).not.toContainText('Entered by you');
  // It builds with the fit tables of the material it was copied from.
  const fits = 'Fit tables: those of ASA, the built-in material this one was copied from.';
  await expect(form(page).getByText(fits)).toBeVisible();

  // Naming another filament makes every value the user's own.
  await form(page).getByLabel('Name').fill('Hochtemperatur-ASA');
  await form(page).getByLabel('Based on').fill('Own blend');
  await form(page).getByLabel('Based on').press('Enter');
  await expect(form(page).getByRole('heading', { level: 4 })).toHaveText('Hochtemperatur-ASA');
  await expect(form(page).getByText('Entered by you')).toHaveCount(4);
  await expect(list(page).getByRole('button', { name: 'Hochtemperatur-ASA Yours', exact: true })).toBeVisible();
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
  await list(page).getByRole('button', { name: 'Hochtemperatur-ASA Yours', exact: true }).click();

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
  // Every field shows that it takes nothing now.
  for (const name of ['Value', 'Based on', 'Load']) await expect(form(page).getByLabel(name)).toHaveCSS('opacity', '0.5');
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
  await expect(dialog).not.toContainText('Passungstabellen:');
  await dialog.getByRole('button', { name: 'Kopie hinzufügen' }).click();
  await expect(dialog).toContainText(
    'Passungstabellen: die von PLA, dem eingebauten Material, von dem dieses kopiert wurde.',
  );
});

/** The scrolling part of the dialog, which holds the list and the form. */
const section = (page: Page) => page.getByRole('dialog').locator('section');

/** The smallest window the app allows (crates/acw-app/tauri.conf.json). */
const SMALLEST = { width: 1024, height: 640 };

/** Opens Settings, Materials in the smallest window, in the language and the theme given. */
async function inSmallest(page: Page, language: 'en' | 'de', theme: 'light' | 'dark') {
  await page.setViewportSize(SMALLEST);
  const { errors } = await open(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const dialog = page.getByRole('dialog');
  await dialog.locator(`[data-action="theme.${theme}"]`).click();
  await dialog.locator(`[data-action="language.${language}"]`).click();
  return { dialog, errors };
}

/** How a field looks, apart from its size. */
const looks = (fields: Locator) =>
  fields.evaluateAll((all) =>
    all.map((field) => {
      const { fontFamily, fontSize, color, backgroundColor, borderTopColor, borderTopWidth, borderTopStyle, borderTopLeftRadius } =
        getComputedStyle(field);
      return { fontFamily, fontSize, color, backgroundColor, borderTopColor, borderTopWidth, borderTopStyle, borderTopLeftRadius };
    }),
  );

/** The texts of the form that do not show whole: wider or higher than their box, or a choice wider than its field. */
const cutOff = (page: Page) =>
  section(page).evaluate((root) => {
    const cut: string[] = [];
    for (const node of root.querySelectorAll<HTMLElement>('.form, .form *')) {
      if (node instanceof HTMLOptionElement) continue;
      if (node instanceof HTMLSelectElement) {
        const whole = node.cloneNode(true) as HTMLSelectElement;
        Object.assign(whole.style, { position: 'absolute', width: 'max-content', maxWidth: 'none' });
        node.after(whole);
        if (whole.offsetWidth > node.offsetWidth) cut.push(`${node.id}: ${node.offsetWidth} of ${whole.offsetWidth} px`);
        whole.remove();
      } else if (node.scrollWidth > node.clientWidth + 1 && node.clientWidth > 0) {
        cut.push(`${node.id || node.textContent}: ${node.clientWidth} of ${node.scrollWidth} px wide`);
      } else if (node instanceof HTMLTextAreaElement && node.scrollHeight > node.clientHeight) {
        cut.push(`${node.id}: ${node.clientHeight} of ${node.scrollHeight} px high`);
      }
    }
    if (root.scrollWidth > root.clientWidth) cut.push('the section scrolls sideways');
    return cut;
  });

for (const [language, theme] of [
  ['en', 'light'],
  ['en', 'dark'],
  ['de', 'light'],
  ['de', 'dark'],
] as const) {
  test(`every field looks as in the other forms and shows its text whole (${language}, ${theme})`, async ({ page }) => {
    const { dialog, errors } = await inSmallest(page, language, theme);
    await dialog.locator('[data-action="settings.section.providers"]').click();
    const [other] = await looks(dialog.locator('#settings-limit-tool_calls'));
    await dialog.locator('[data-action="settings.section.materials"]').click();

    for (const id of ['pla', 'petg', 'asa', 'abs', 'pa', 'pa-cf', 'tpu']) {
      await dialog.locator(`[data-action="materials.pick.${id}"]`).click();
      // Every group shows its fields, and none is red for want of a number.
      for (const box of await dialog.getByRole('checkbox').all()) await box.check();
      const fields = dialog.locator('.form :is(input:not([type="checkbox"]), textarea, select)');
      await expect(fields).toHaveCount(14);
      const empty = dialog.locator('.form input[aria-invalid="true"]');
      while ((await empty.count()) > 0) await empty.first().fill('1.5');
      expect(await looks(fields)).toEqual(Array(14).fill(other));
      expect(await cutOff(page), id).toEqual([]);
    }
    expect(errors).toEqual([]);
  });
}

test('a text field grows with its text, and a pasted line break becomes a space', async ({ page }) => {
  await inSmallest(page, 'en', 'light');
  await settings(page).getByRole('button', { name: 'Materials' }).click();
  const bars = form(page).getByLabel('Test bars').first();
  const before = (await bars.boundingBox())!.height;
  await bars.fill('Dry test bars,\r\n  annealed at 80 °C for 6 h\nand dried for 48 h, then kept in a dry box for a week before the test');
  await expect(bars).toHaveValue(
    'Dry test bars, annealed at 80 °C for 6 h and dried for 48 h, then kept in a dry box for a week before the test',
  );
  expect((await bars.boundingBox())!.height).toBeGreaterThan(before);
  expect(await cutOff(page)).toEqual([]);
  // Enter saves, as in a field of one line.
  await bars.press('Enter');
  await expect(list(page).getByRole('button', { name: 'PLA' })).toContainText('Edited');
  await expect(bars).toHaveValue(/for a week before the test$/);
});

test('the list stays in view while the form scrolls', async ({ page }) => {
  await inSmallest(page, 'en', 'light');
  await settings(page).getByRole('button', { name: 'Materials' }).click();
  const names = list(page).getByRole('button');
  await form(page).getByRole('button', { name: 'Save' }).scrollIntoViewIfNeeded();
  expect(await section(page).evaluate((s) => s.scrollTop)).toBeGreaterThan(400);
  for (const name of await names.all()) await expect(name).toBeInViewport({ ratio: 0.99 });
  // Another material is one click away, without scrolling up.
  await names.filter({ hasText: 'ABS' }).click();
  await expect(form(page).getByRole('heading', { level: 4 })).toHaveText('ABS');
  await expect(names.filter({ hasText: 'ABS' })).toBeInViewport({ ratio: 0.99 });
  expect(await section(page).evaluate((s) => s.scrollTop)).toBeGreaterThan(400);

  // More materials than fit: the list scrolls by itself and shows each new one.
  for (let i = 0; i < 9; i++) {
    await form(page).getByRole('button', { name: 'Add a copy' }).click();
    await expect(names).toHaveCount(8 + i);
    await expect(list(page).locator('[aria-pressed="true"]')).toBeInViewport({ ratio: 0.99 });
  }
  expect(await list(page).evaluate((l) => l.scrollHeight > l.clientHeight)).toBe(true);
  await expect(list(page)).toBeInViewport({ ratio: 0.99 });
});

test('a name in the list stands on one line, and its tooltip shows it whole', async ({ page }) => {
  await inSmallest(page, 'de', 'light');
  const dialog = page.getByRole('dialog');
  await dialog.locator('[data-action="settings.section.materials"]').click();
  const row = (id: string) => dialog.locator(`[data-action="materials.pick.${id}"] .name`);
  const line = (await row('pla').boundingBox())!.height;
  const whole = (id: string) => row(id).evaluate((name) => name.scrollWidth <= name.clientWidth);

  await dialog.locator('[data-action="materials.pick.asa"]').click();
  await dialog.locator('[data-action="materials.copy"]').click();
  await expect(row('user-asa-kopie')).toHaveText('ASA (Kopie)');
  expect((await row('user-asa-kopie').boundingBox())!.height).toBe(line);
  expect(await whole('user-asa-kopie')).toBe(true);

  const long = 'Hochtemperatur-ASA mit Kohlenstofffasern vom Händler um die Ecke';
  await dialog.getByLabel('Name').fill(long);
  await dialog.getByLabel('Name').press('Enter');
  await expect(row('user-asa-kopie')).toHaveText(long);
  expect((await row('user-asa-kopie').boundingBox())!.height).toBe(line);
  expect(await whole('user-asa-kopie')).toBe(false);
  await expect(row('user-asa-kopie')).toHaveCSS('text-overflow', 'ellipsis');
  await expect(dialog.locator('[data-action="materials.pick.user-asa-kopie"]')).toHaveAttribute('title', `${long} anzeigen`);
  // The form names it whole, on as many lines as it takes.
  await expect(dialog.getByRole('heading', { level: 4 })).toHaveText(long);
  expect(await cutOff(page)).toEqual([]);
  // So does the question before it is deleted.
  await dialog.locator('[data-action="materials.delete"]').click();
  await expect(dialog.getByText(`${long} löschen?`)).toBeVisible();
  expect(await cutOff(page)).toEqual([]);
});
