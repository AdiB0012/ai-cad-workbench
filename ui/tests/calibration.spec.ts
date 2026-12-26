import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// Settings > Printers and calibration (F-501): the fit table of a printer
// and material, and the wizard that saves the coupon, takes the report of
// each hole and saves the table the core's rules engine gives for it.

const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings' });
const wizard = (page: Page) => settings(page).getByRole('region', { name: 'Calibration', exact: true });

const PEG = ['no_fit', 'press', 'press', 'sliding', 'sliding', 'loose', 'loose', 'loose'];
const STEEL = ['no_fit', 'no_fit', 'sliding', 'sliding', 'loose', 'loose', 'loose', 'loose'];
const HOLES = ['0.00', '0.05', '0.10', '0.15', '0.20', '0.25', '0.30', '0.40'];

async function openCalibration(page: Page): Promise<void> {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await settings(page).getByRole('button', { name: 'Printers and calibration' }).click();
  await expect(settings(page).getByRole('heading', { level: 3 })).toHaveText('Printers and calibration');
}

async function report(page: Page, peg: string[], steel: string[]): Promise<void> {
  for (const [row, fits] of [
    ['Printed peg', peg],
    ['6 mm steel pin', steel],
  ] as const) {
    for (const [i, fit] of fits.entries()) {
      await wizard(page).getByLabel(`${row} in the ${HOLES[i]} mm hole`).selectOption(fit);
    }
  }
}

async function calls(page: Page, command: string): Promise<unknown[]> {
  return page.evaluate(
    (name) => window.__acwMockCore?.calls.filter((c) => c.command === name).map((c) => c.args) ?? [],
    command,
  );
}

test('the default table shows its values and sources until the pair is calibrated', async ({ page }) => {
  const { errors, outside } = await open(page);
  await openCalibration(page);
  const card = settings(page).getByRole('region', { name: 'Fit table' });
  await expect(card).toContainText('Default, not calibrated');
  await expect(card.getByRole('row', { name: 'Press' })).toContainText('0.10 mm per side');
  await expect(card.getByRole('row', { name: 'Sliding' })).toContainText('0.20 mm per side');
  await expect(card.getByRole('row', { name: 'Hole shrink' })).toContainText('0.186 mm per side');
  // Sources are text, not links: the window opens no page.
  await expect(card).toContainText(
    'https://www.sovol3d.com/blogs/news/fdm-3d-printing-tolerances-clearances-how-to-design-parts-that-fit',
  );
  await expect(card.getByRole('listitem')).toHaveCount(6);
  await expect(card.getByRole('link')).toHaveCount(0);

  await settings(page).getByLabel('Material', { exact: true }).selectOption('petg');
  await expect(card.getByRole('row', { name: 'Sliding' })).toContainText('0.25 mm per side');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the wizard saves the coupon, previews the report and saves the calibration', async ({ page }) => {
  const { errors, outside } = await open(page);
  await openCalibration(page);
  await settings(page).getByRole('button', { name: 'Calibrate…' }).click();
  await expect(wizard(page)).toBeVisible();
  await expect(settings(page).getByLabel('Printer', { exact: true })).toBeDisabled();

  await wizard(page).getByRole('button', { name: 'Save coupon…' }).click();
  await expect(wizard(page)).toContainText('Saved (93 kB). Open it in your slicer.');
  expect(await calls(page, 'calibration_save_coupon')).toEqual([
    { title: 'Save the fit-test coupon', filter: '3MF file' },
  ]);

  const save = wizard(page).getByRole('button', { name: 'Save calibration' });
  await expect(save).toBeDisabled();
  await expect(wizard(page)).toContainText('Choose a fit for every hole to see the table.');
  await report(page, PEG, STEEL);

  const result = wizard(page).getByRole('table', { name: 'The calibrated table' });
  await expect(result.getByRole('row', { name: 'Press' })).toContainText('0.05 mm per side');
  await expect(result.getByRole('row', { name: 'Press' })).toContainText('0.10 mm per side');
  await expect(result.getByRole('row', { name: 'Sliding' })).toContainText('0.15 mm per side');
  await expect(result.getByRole('row', { name: 'Loose' })).toContainText('0.25 mm per side');
  await expect(result.getByRole('row', { name: 'Hole shrink' })).toContainText('0.10 mm per side');

  await save.click();
  await expect(wizard(page)).toBeHidden();
  const card = settings(page).getByRole('region', { name: 'Fit table' });
  await expect(card).toContainText('Calibrated');
  await expect(card).not.toContainText('Default, not calibrated');
  await expect(card).toContainText('Saved. The Bambu Lab P1S with PLA is calibrated.');
  await expect(card.getByRole('row', { name: 'Sliding' })).toContainText('0.15 mm per side');
  expect(await calls(page, 'calibration_save')).toEqual([
    { printer: 'bambu-lab-p1s', material: 'pla', report: { peg: PEG, steel: STEEL } },
  ]);

  // The other printer keeps its default table.
  await settings(page).getByLabel('Printer', { exact: true }).selectOption('bambu-lab-p1p');
  await expect(card).toContainText('Default, not calibrated');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('step 2 shows how each piece is tried and what each fit feels like', async ({ page }) => {
  const { errors } = await open(page);
  await openCalibration(page);
  await settings(page).getByRole('button', { name: 'Calibrate…' }).click();
  const step = wizard(page);
  await expect(step).toContainText('Start at 00, the tightest hole, and go on to 40.');
  await expect(step).toContainText('15 means 0.15 mm');
  const tries = step.getByRole('listitem');
  await expect(tries.locator('strong')).toHaveText(['Printed peg', '6 mm steel pin', 'Printed key']);
  // Each has its picture, with the numbers of the coupon's columns on it, all at one size.
  await expect(tries.locator('svg')).toHaveCount(3);
  for (const picture of await tries.locator('svg').all()) {
    await expect(picture.locator('text')).toHaveText(['10', '15', '20']);
    expect((await picture.boundingBox())?.height).toBe(150);
  }
  // The four fits stand there by the names the report's lists use.
  await expect(step.getByRole('term')).toHaveText(['No fit', 'Press', 'Sliding', 'Loose']);
  const options = step.getByLabel('Printed peg in the 0.00 mm hole').getByRole('option');
  await expect(options).toHaveText(['–', 'No fit', 'Press', 'Sliding', 'Loose']);
  expect(errors).toEqual([]);
});

test('a report the rules refuse says why and cannot be saved', async ({ page }) => {
  const { errors } = await open(page);
  await openCalibration(page);
  await settings(page).getByRole('button', { name: 'Calibrate…' }).click();
  // The peg slides in the 0.15 mm hole but only presses in the 0.20 mm one.
  const peg = [...PEG];
  peg[4] = 'press';
  await report(page, peg, STEEL);
  await expect(wizard(page).getByRole('alert')).toContainText('The report does not give a fit table.');
  await expect(wizard(page).getByRole('alert')).toContainText(
    'calibration of bambu-lab-p1s pla: the peg row is tighter at 0.2 mm (press) than at 0.15 mm (sliding): ' +
      'test those holes again',
  );
  await expect(wizard(page).getByRole('button', { name: 'Save calibration' })).toBeDisabled();

  // Fixing the cell brings the table back.
  await wizard(page).getByLabel('Printed peg in the 0.20 mm hole').selectOption('sliding');
  await expect(wizard(page).getByRole('alert')).toBeHidden();
  await expect(wizard(page).getByRole('button', { name: 'Save calibration' })).toBeEnabled();

  // Cancel leaves the default table as it was.
  await wizard(page).getByRole('button', { name: 'Cancel' }).click();
  await expect(wizard(page)).toBeHidden();
  await expect(settings(page).getByRole('region', { name: 'Fit table' })).toContainText('Default, not calibrated');
  expect(await calls(page, 'calibration_save')).toEqual([]);
  expect(errors).toEqual([]);
});

test('saving the coupon reports a missing worker, and a closed dialog says nothing', async ({ page }) => {
  await open(page);
  await openCalibration(page);
  await settings(page).getByRole('button', { name: 'Calibrate…' }).click();
  await page.evaluate(() => window.__acwMockCore?.saveCouponAs(null));
  await wizard(page).getByRole('button', { name: 'Save coupon…' }).click();
  await expect(wizard(page).getByRole('button', { name: 'Save coupon…' })).toBeEnabled();
  await expect(wizard(page).getByRole('status')).toHaveCount(0);
  await expect(wizard(page).getByRole('alert')).toHaveCount(0);

  await page.evaluate(() => window.__acwMockCore?.saveCouponAs({ code: 'no_geometry', detail: '' }));
  await wizard(page).getByRole('button', { name: 'Save coupon…' }).click();
  await expect(wizard(page).getByRole('alert')).toContainText(
    'The geometry worker is not running, so nothing can be built or read.',
  );
});

test('without the library a calibration is not kept, and the section says why', async ({ page }) => {
  const { errors } = await open(page);
  await page.evaluate(() =>
    window.__acwMockCore?.closeLibrary({ code: 'library', detail: 'the file is locked' }),
  );
  await openCalibration(page);
  // The printers above say why theirs are missing; the fit tables say it here.
  await expect(settings(page).getByRole('alert').last()).toContainText(
    'The library database reported an error. the saved fit calibrations cannot be read: the file is locked',
  );
  // The default tables show all the same.
  await expect(settings(page).getByRole('region', { name: 'Fit table' })).toContainText('Default, not calibrated');
  await settings(page).getByRole('button', { name: 'Calibrate…' }).click();
  await report(page, PEG, STEEL);
  await wizard(page).getByRole('button', { name: 'Save calibration' }).click();
  await expect(wizard(page).getByRole('alert')).toContainText(
    'The library database is not open, so the change cannot be kept. ' +
      'the library database cannot keep fit calibrations: the file is locked',
  );
  await expect(wizard(page)).toBeVisible();
  await expect(settings(page).getByRole('region', { name: 'Fit table' })).toContainText('Default, not calibrated');
  expect(errors).toEqual([]);
});

test.describe('in German', () => {
  test.use({ locale: 'de-DE' });

  test('fits show in the UI language', async ({ page }) => {
    await page.goto('/');
    await page.getByRole('button', { name: 'Einstellungen', exact: true }).click();
    const dialog = page.getByRole('dialog', { name: 'Einstellungen' });
    await dialog.getByRole('button', { name: 'Drucker und Kalibrierung' }).click();
    const card = dialog.getByRole('region', { name: 'Passungstabelle' });
    await expect(card.getByRole('row', { name: 'Lochschwund' })).toContainText('0,186 mm je Seite');
    await expect(card.getByRole('row', { name: 'Presspassung' })).toContainText('0,10 mm je Seite');
    await dialog.getByRole('button', { name: 'Kalibrieren…' }).click();
    const wizard = dialog.getByRole('region', { name: 'Kalibrierung', exact: true });
    await expect(wizard.getByLabel('Gedruckter Stift im Loch mit 0,05 mm')).toBeVisible();
    await expect(wizard.getByRole('row', { name: /^05/ })).toContainText('0,05 mm je Seite');
  });

  test('step 2 says the same', async ({ page }) => {
    await page.goto('/');
    await page.getByRole('button', { name: 'Einstellungen', exact: true }).click();
    const dialog = page.getByRole('dialog', { name: 'Einstellungen' });
    await dialog.getByRole('button', { name: 'Drucker und Kalibrierung' }).click();
    await dialog.getByRole('button', { name: 'Kalibrieren…' }).click();
    const step = dialog.getByRole('region', { name: 'Kalibrierung', exact: true });
    await expect(step).toContainText('15 heißt 0,15 mm');
    await expect(step.getByRole('listitem').locator('strong')).toHaveText([
      'Gedruckter Stift',
      'Stahlstift 6 mm',
      'Gedruckte Feder',
    ]);
    await expect(step.getByRole('term')).toHaveText(['Passt nicht', 'Pressen', 'Gleiten', 'Locker']);
  });
});

test('a coupon saved after the wizard was closed and opened again is not shown', async ({ page }) => {
  const { errors } = await open(page);
  await openCalibration(page);
  await settings(page).getByRole('button', { name: 'Calibrate…' }).click();
  await page.evaluate(() => window.__acwMockCore?.slow('calibration_save_coupon', 400));
  await wizard(page).getByRole('button', { name: 'Save coupon…' }).click();
  await wizard(page).getByRole('button', { name: 'Cancel' }).click();
  await settings(page).getByRole('button', { name: 'Calibrate…' }).click();
  await page.waitForTimeout(600);
  await expect(wizard(page).getByRole('status')).toHaveCount(0);
  await expect(wizard(page).getByRole('button', { name: 'Save coupon…' })).toBeEnabled();
  expect(await calls(page, 'calibration_save_coupon')).toHaveLength(1);
  expect(errors).toEqual([]);
});
