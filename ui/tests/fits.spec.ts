import { expect, test, type Page } from '@playwright/test';
import { called, open } from './app';

// A part whose holes take their size from a default fit table shows a
// note in the Checks tab (F-501). Until the printer and material are
// calibrated, its button opens the calibration; then one click moves the
// project to the calibration, the tab lists each size that changed, and
// one undo takes it back. The mocked core sizes heat-insert holes as the
// rules engine does: the M3 insert's 4.0 mm hole plus twice the hole
// shrink at that size.

const panel = (page: Page) => page.getByRole('region', { name: 'Checks and history' });
const part = (page: Page, id: string) => panel(page).getByRole('region', { name: called(id), exact: true });
const fits = (page: Page, id: string) => part(page, id).locator('li[data-check="fits"]');
const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings' });
const wizard = (page: Page) => settings(page).getByRole('region', { name: 'Calibration', exact: true });

/** The enclosure's target in targets.lock. */
const PETG = 'bambu_lab_p1s_0_4_stainless_steel_textured_pei_petg';
const PEG = ['no_fit', 'press', 'press', 'sliding', 'sliding', 'loose', 'loose', 'loose'];
const STEEL = ['no_fit', 'no_fit', 'sliding', 'sliding', 'loose', 'loose', 'loose', 'loose'];
const HOLES = ['0.00', '0.05', '0.10', '0.15', '0.20', '0.25', '0.30', '0.40'];
const TIGHTER = ['no_fit', 'no_fit', 'no_fit', 'sliding', 'loose', 'loose', 'loose', 'loose'];

async function openEnclosure(page: Page): Promise<void> {
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/enclosure'));
  await page.getByRole('complementary', { name: 'Project', exact: true }).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText('enclosure');
}

async function openCalibration(page: Page): Promise<void> {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await settings(page).getByRole('button', { name: 'Printers and calibration' }).click();
}

/** Calibrates the P1S with PETG in the open settings: with `STEEL`, the report gives a hole shrink of 0.10 mm. */
async function calibratePetg(page: Page, steel = STEEL): Promise<void> {
  await expect(settings(page).getByRole('heading', { level: 3 })).toHaveText('Printers and calibration');
  await settings(page).getByLabel('Material', { exact: true }).selectOption('petg');
  await settings(page).getByRole('button', { name: 'Calibrate…' }).click();
  for (const [row, report] of [
    ['Printed peg', PEG],
    ['6 mm steel pin', steel],
  ] as const) {
    for (const [i, fit] of report.entries()) {
      await wizard(page).getByLabel(`${row} in the ${HOLES[i]} mm hole`).selectOption(fit);
    }
  }
  await wizard(page).getByRole('button', { name: 'Save calibration' }).click();
  await expect(settings(page)).toContainText('Saved. The Bambu Lab P1S with PETG is calibrated.');
  await settings(page).getByRole('button', { name: 'Close settings' }).click();
  await expect(settings(page)).toBeHidden();
}

async function edits(page: Page): Promise<unknown[]> {
  return page.evaluate(
    () => window.__acwMockCore?.calls.filter((c) => c.command === 'edit_call').map((c) => c.args) ?? [],
  );
}

test('a part on default fits moves to the calibration in one click, and undo takes it back (F-501)', async ({ page }) => {
  const { errors, outside } = await open(page);
  await openEnclosure(page);

  // Only the lid's inserts take a fit table; the cover's plain holes do not.
  const note = fits(page, 'lid');
  await expect(note).toHaveAttribute('data-status', 'note');
  await expect(note).toContainText('Default fits');
  await expect(note).toContainText('Heat-insert holes use the uncalibrated PETG fit table. Print the fit coupon to measure your printer.');
  await expect(note).toContainText('Note');
  await expect(fits(page, 'cover')).toHaveCount(0);
  await expect(part(page, 'cover').locator('li[data-check="overhang"]')).toBeVisible();

  // Before a calibration, the button leads to one.
  await note.getByRole('button', { name: 'Print fit coupon' }).click();
  await calibratePetg(page);
  await expect(note).toContainText('Heat-insert holes use the uncalibrated PETG fit table. Your calibration is ready to use.');
  // Saving a calibration changes no project by itself (AD-13).
  expect(await edits(page)).toEqual([]);

  await note.getByRole('button', { name: 'Use calibrated fits' }).click();
  await expect(note).toHaveCount(0);
  // The list of what a new target changed says what the move did (F-805).
  const change = panel(page).getByRole('group', { name: 'Target changed' });
  await expect(change).toContainText('2 parts checked again: no status changed, 1 size moved.');
  await expect(change).toContainText(
    'Bambu Lab P1S · 0.4 mm nozzle · PETG · Bambu Textured PEI Plate: default fits → your calibration',
  );
  await expect(change).toContainText('Inserts: Ø 4.404 → 4.217 mm');
  // The clicked button went with its row, so the list has its focus.
  await expect(change).toBeFocused();
  expect(await edits(page)).toEqual([
    { tool: 'apply_calibration', input: { targets: [PETG] }, label: 'Use calibrated fits', confirmed: true, based_on: expect.any(Number) },
  ]);

  // One undo step brings the default table and the note back.
  await page.getByRole('banner').getByRole('button', { name: 'Undo' }).click();
  await expect(change).toContainText('your calibration → default fits');
  await expect(change).toContainText('Inserts: Ø 4.217 → 4.404 mm');
  await expect(note).toContainText('Your calibration is ready to use.');
  await expect(note.getByRole('button', { name: 'Use calibrated fits' })).toBeVisible();
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a part on another calibration than the library\'s is flagged, and the move lists what changed', async ({ page }) => {
  const { errors } = await open(page);
  await openEnclosure(page);
  await fits(page, 'lid').getByRole('button', { name: 'Print fit coupon' }).click();
  await calibratePetg(page);
  await fits(page, 'lid').getByRole('button', { name: 'Use calibrated fits' }).click();
  await expect(fits(page, 'lid')).toHaveCount(0);

  // The same report again gives the same table: nothing to move to.
  await openCalibration(page);
  await calibratePetg(page);
  await expect(fits(page, 'lid')).toHaveCount(0);

  // A steel pin that slides only from the 0.15 mm hole on gives a larger hole shrink.
  await openCalibration(page);
  await calibratePetg(page, TIGHTER);
  const note = fits(page, 'lid');
  await expect(note).toContainText('Different calibration');
  await expect(note).toContainText(
    'Heat-insert holes use another PETG calibration than the one in Settings. You can move to the one in Settings.',
  );
  await note.getByRole('button', { name: 'Use calibrated fits' }).click();
  await expect(note).toHaveCount(0);
  const change = panel(page).getByRole('group', { name: 'Target changed' });
  await expect(change).toContainText('another calibration');
  await expect(change).toContainText(/Inserts: Ø 4\.217 → 4\.\d+ mm/);
  expect(errors).toEqual([]);
});

test('a calibration without the steel pin says which features wait for it, and takes it later', async ({ page }) => {
  const { errors } = await open(page);
  await openEnclosure(page);
  const note = fits(page, 'lid');
  await note.getByRole('button', { name: 'Print fit coupon' }).click();
  await settings(page).getByLabel('Material', { exact: true }).selectOption('petg');
  await settings(page).getByRole('button', { name: 'Calibrate…' }).click();
  const answer = (piece: string, hole: string, feels: string) =>
    wizard(page).getByLabel(`${piece} in the ${hole} mm hole`).selectOption({ label: feels });
  await answer('Printed peg', '0.00', 'Does not go in');
  await answer('Printed peg', '0.05', 'Goes in with force');
  await answer('Printed peg', '0.10', 'Wobbles');
  await wizard(page).getByRole('button', { name: 'Save calibration' }).click();
  await settings(page).getByRole('button', { name: 'Close settings' }).click();
  await note.getByRole('button', { name: 'Use calibrated fits' }).click();

  // The inserts take the hole shrink, which only a steel pin measures.
  await expect(note).toContainText('Fit not measured yet');
  await expect(note).toContainText(
    'Heat-insert holes need a value that your PETG calibration has not measured yet. ' +
      'Try a steel pin in the holes of the coupon to measure it.',
  );
  const project = page.getByRole('complementary', { name: 'Project', exact: true });
  await project.getByRole('button', { name: called('lid'), exact: true }).click();
  await page.locator('[data-feature="lid.inserts"]').click();
  await project.getByRole('button', { name: /^Why is Diameter / }).click();
  const why = project.getByRole('group', { name: /^Why: Diameter/ });
  await expect(why).toContainText('Your calibration, which has not measured every value yet');
  await expect(why).toContainText('Not measured yet: a hole shrinks by no more than the room your printed peg moves in');

  // Print prep says it too, and leads to the same form.
  const mode = page.getByRole('navigation', { name: 'Mode' });
  await mode.getByRole('button', { name: 'Print prep' }).click();
  const printer = project.getByRole('region', { name: 'Printer', exact: true });
  await expect(printer).toContainText('Fit table: calibrated in part');
  await printer.getByRole('button', { name: 'Enter the steel pin' }).click();
  await expect(wizard(page).getByRole('heading').first()).toHaveText('Try the steel pin');
  await wizard(page).getByRole('button', { name: 'Cancel' }).click();
  await settings(page).getByRole('button', { name: 'Close settings' }).click();
  await mode.getByRole('button', { name: 'Design' }).click();

  // The form asks for the steel pin alone, for the printer and the material of the part.
  await note.getByRole('button', { name: 'Enter the steel pin' }).click();
  await expect(settings(page).getByLabel('Material', { exact: true })).toHaveValue('petg');
  await expect(wizard(page).getByLabel(/^Printed peg/)).toHaveCount(0);
  await answer('6 mm steel pin', '0.00', 'Does not go in');
  await answer('6 mm steel pin', '0.05', 'Moves, no wobble');
  await answer('6 mm steel pin', '0.10', 'Wobbles');
  await wizard(page).getByRole('button', { name: 'Save calibration' }).click();
  await settings(page).getByRole('button', { name: 'Close settings' }).click();
  await expect(note).toContainText('Different calibration');
  await expect(note).toContainText('You can move to the one in Settings.');
  await note.getByRole('button', { name: 'Use calibrated fits' }).click();
  await expect(note).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('the palette offers the move only while a calibration is ready (NF-20)', async ({ page }) => {
  const { errors } = await open(page);
  await openEnclosure(page);
  await page.keyboard.press('Control+K');
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  const search = palette.getByRole('combobox', { name: 'Command palette' });
  await search.fill('calibrated fit');
  await expect(palette.getByRole('option').filter({ hasText: 'calibrated fit tables' })).toHaveAttribute('aria-disabled', 'true');
  await search.fill('fit coupon');
  const coupon = palette.getByRole('option').filter({ hasText: 'fit coupon' });
  await expect(coupon).toBeVisible();
  await expect(coupon).not.toHaveAttribute('aria-disabled', 'true');
  expect(errors).toEqual([]);
});
