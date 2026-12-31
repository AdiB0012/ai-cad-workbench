import { expect, test, type Locator, type Page } from '@playwright/test';
import { open } from './app';

// Settings > Printers and calibration (F-501): the fit table of a printer
// and material, and the wizard that saves the coupon, takes the report of
// each hole and saves the table the core's rules engine gives for it. The
// printed peg and the steel pin are reported together or one at a time.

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

/** Where each value of a calibrated table comes from: measured, between two holes, or not measured yet. */
const basis = (table: Locator) => table.locator('[data-basis]');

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

test('in a small window the steps come into view, and another section starts at its top', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 640 });
  await open(page);
  await openCalibration(page);
  await settings(page).getByRole('button', { name: 'Calibrate…' }).click();
  await expect(wizard(page).getByRole('button', { name: 'Save coupon…' })).toBeInViewport({ ratio: 1 });
  await settings(page).getByRole('navigation', { name: 'Settings sections' }).getByRole('button', { name: 'Materials' }).click();
  await expect(settings(page).getByRole('heading', { level: 3, name: 'Materials' })).toBeInViewport({ ratio: 1 });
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
  await expect(wizard(page)).toContainText('Answer for the printed peg, the steel pin or both to see the table.');
  await report(page, PEG, STEEL);

  const result = wizard(page).getByRole('table', { name: 'The calibrated table' });
  await expect(result.getByRole('row', { name: 'Press' })).toContainText('0.05 mm per side');
  await expect(result.getByRole('row', { name: 'Press' })).toContainText('0.10 mm per side');
  await expect(result.getByRole('row', { name: 'Sliding' })).toContainText('0.15 mm per side');
  await expect(result.getByRole('row', { name: 'Loose' })).toContainText('0.25 mm per side');
  await expect(result.getByRole('row', { name: 'Hole shrink' })).toContainText('0.10 mm per side');
  await expect(basis(result)).toHaveText(['Measured', 'Measured', 'Measured', 'Measured']);

  await save.click();
  await expect(wizard(page)).toBeHidden();
  const card = settings(page).getByRole('region', { name: 'Fit table' });
  await expect(card).toContainText('Calibrated');
  await expect(card).not.toContainText('Default, not calibrated');
  await expect(card).toContainText('Saved. The Bambu Lab P1S with PLA is calibrated.');
  await expect(card.getByRole('row', { name: 'Sliding' })).toContainText('0.15 mm per side');
  await expect(card.getByRole('button')).toHaveText(['Calibrate…']);
  expect(await calls(page, 'calibration_save')).toEqual([
    { printer: 'bambu-lab-p1s', material: 'pla', report: { peg: PEG, steel: STEEL } },
  ]);

  // The other printer keeps its default table.
  await settings(page).getByLabel('Printer', { exact: true }).selectOption('bambu-lab-p1p');
  await expect(card).toContainText('Default, not calibrated');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a precise print is saved from three answers without a steel pin, which is added later', async ({ page }) => {
  const { errors } = await open(page);
  await openCalibration(page);
  const card = settings(page).getByRole('region', { name: 'Fit table' });
  await settings(page).getByRole('button', { name: 'Calibrate…' }).click();

  // The peg does not go into 00, fits 05 and wobbles from 10 on: nobody has to say the same of the wider holes.
  const list = (hole: string, piece = 'Printed peg') => wizard(page).getByLabel(`${piece} in the ${hole} mm hole`);
  await list('0.10').selectOption({ label: 'Wobbles' });
  for (const hole of HOLES.slice(3)) await expect(list(hole)).toHaveValue('loose');
  await expect(wizard(page)).toContainText('Some holes still need an answer: Printed peg.');
  await expect(wizard(page).getByRole('button', { name: 'Save calibration' })).toBeDisabled();
  await list('0.00').selectOption({ label: 'Does not go in' });
  await list('0.05').selectOption({ label: 'Moves, no wobble' });

  // A fit no hole showed lies between two holes, and the hole shrink is not measured.
  const result = wizard(page).getByRole('table', { name: 'The calibrated table' });
  const row = (table: Locator, name: string) => table.getByRole('row', { name });
  await expect(row(result, 'Press')).toContainText('0.025 mm per side');
  await expect(row(result, 'Sliding')).toContainText('0.05 mm per side');
  await expect(row(result, 'Loose')).toContainText('0.10 mm per side');
  await expect(row(result, 'Hole shrink')).toContainText('0.05 mm per side');
  await expect(basis(result)).toHaveText(['Between two holes', 'Measured', 'Measured', 'Not measured yet']);
  await expect(wizard(page)).toContainText('The hole shrink is not measured yet.');

  await wizard(page).getByRole('button', { name: 'Save calibration' }).click();
  await expect(card).toContainText('Saved. The Bambu Lab P1S with PLA is calibrated.');
  await expect(basis(card)).toHaveText(['Between two holes', 'Measured', 'Measured', 'Not measured yet']);
  const peg = ['no_fit', 'sliding', 'loose', 'loose', 'loose', 'loose', 'loose', 'loose'];
  expect(await calls(page, 'calibration_save')).toEqual([{ printer: 'bambu-lab-p1s', material: 'pla', report: { peg } }]);

  // Later, with a steel pin at hand, the form asks for that one alone and keeps the rest.
  await expect(card.getByRole('button')).toHaveText(['Enter the steel pin…', 'Calibrate…']);
  await card.getByRole('button', { name: 'Enter the steel pin…' }).click();
  await expect(wizard(page).getByRole('heading').first()).toHaveText('Try the steel pin');
  await expect(wizard(page).getByRole('listitem').locator('strong')).toHaveText(['6 mm steel pin']);
  await expect(wizard(page)).not.toContainText('Leave its column empty');
  await expect(wizard(page).getByRole('button', { name: 'Save coupon…' })).toHaveCount(0);
  await expect(wizard(page).getByLabel(/^Printed peg/)).toHaveCount(0);
  await list('0.05', '6 mm steel pin').selectOption({ label: 'Moves, no wobble' });
  await list('0.00', '6 mm steel pin').selectOption({ label: 'Goes in with force' });
  await list('0.10', '6 mm steel pin').selectOption({ label: 'Wobbles' });
  await expect(basis(result)).toHaveText(['Between two holes', 'Measured', 'Measured', 'Measured']);
  await expect(row(result, 'Press')).toContainText('0.025 mm per side');
  await wizard(page).getByRole('button', { name: 'Save calibration' }).click();
  await expect(basis(card)).toHaveText(['Between two holes', 'Measured', 'Measured', 'Measured']);
  await expect(card.getByRole('button')).toHaveText(['Calibrate…']);
  const steel = ['press', 'sliding', 'loose', 'loose', 'loose', 'loose', 'loose', 'loose'];
  expect((await calls(page, 'calibration_save')).at(-1)).toEqual({ printer: 'bambu-lab-p1s', material: 'pla', report: { steel } });
  expect(errors).toEqual([]);
});

test('an answer that is taken back goes back to what follows from the others', async ({ page }) => {
  await open(page);
  await openCalibration(page);
  await settings(page).getByRole('button', { name: 'Calibrate…' }).click();
  const list = (hole: string) => wizard(page).getByLabel(`Printed peg in the ${hole} mm hole`);
  await list('0.10').selectOption('loose');
  await list('0.30').selectOption('sliding');
  await expect(list('0.30')).toHaveValue('sliding');
  await list('0.30').selectOption('');
  await expect(list('0.30')).toHaveValue('loose');
  // Without the answer it follows from, it is open again.
  await list('0.10').selectOption('');
  await expect(list('0.30')).toHaveValue('');
  await expect(wizard(page)).toContainText('Answer for the printed peg, the steel pin or both to see the table.');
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
  await expect(step.getByRole('term')).toHaveText(['Does not go in', 'Goes in with force', 'Moves, no wobble', 'Wobbles']);
  const options = step.getByLabel('Printed peg in the 0.00 mm hole').getByRole('option');
  await expect(options).toHaveText(['–', 'Does not go in', 'Goes in with force', 'Moves, no wobble', 'Wobbles']);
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
  await expect(wizard(page).getByRole('alert')).toHaveText(
    'A wider hole feels tighter than the one before it. Try those two holes again.',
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
    await expect(wizard.getByRole('row', { name: /^05/ })).toContainText('0,05 mm');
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
    await expect(step.getByRole('term')).toHaveText([
      'Geht nicht hinein',
      'Geht mit Kraft hinein',
      'Gleitet, wackelt nicht',
      'Wackelt',
    ]);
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
