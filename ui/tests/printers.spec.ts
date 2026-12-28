import { expect, test, type Page } from '@playwright/test';
import { makeEmpty, open } from './app';

// Settings > Printers and calibration, the printers (F-500, F-801): the
// built-in ones, the import from OrcaSlicer and PrusaSlicer, the printer
// new projects start with, and removing an imported one. The mocked
// computer has both slicers, with made-up printers.

const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings' });
const list = (page: Page) => settings(page).getByRole('list', { name: 'Printers' });
const row = (page: Page, name: string) => list(page).getByRole('listitem').filter({ hasText: name });
const importer = (page: Page) => settings(page).getByRole('region', { name: 'Import from a slicer' });
const preset = (page: Page, name: string) => importer(page).getByRole('listitem').filter({ hasText: name });
const fits = (page: Page) => settings(page).getByRole('region', { name: 'Fit table' });

async function openPrinters(page: Page): Promise<void> {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await settings(page).getByRole('button', { name: 'Printers and calibration' }).click();
  await expect(settings(page).getByRole('heading', { level: 3 })).toHaveText('Printers and calibration');
}

async function openImport(page: Page): Promise<void> {
  await openPrinters(page);
  await settings(page).getByRole('button', { name: 'Import from a slicer…' }).click();
  await expect(importer(page).getByRole('group', { name: 'OrcaSlicer' })).toBeVisible();
}

test('a printer is imported from a slicer and starts with default fit tables', async ({ page }) => {
  const { errors, outside } = await open(page);
  await openPrinters(page);
  await expect(list(page).getByRole('listitem')).toHaveCount(2);
  await expect(row(page, 'Bambu Lab P1S')).toContainText('Built-in');
  await expect(row(page, 'Bambu Lab P1S')).toContainText('For new projects');
  await expect(row(page, 'Bambu Lab P1S')).toContainText('256 × 256 × 256 mm');
  await expect(row(page, 'Bambu Lab P1S').getByRole('button')).toHaveCount(0);

  await settings(page).getByRole('button', { name: 'Import from a slicer…' }).click();
  await expect(preset(page, 'Workshop Ender')).toContainText(
    '220 × 220 × 245 mm · 0.4 mm brass nozzle · layers 0.08 to 0.32 mm',
  );
  // What cannot be imported says why and has no button.
  await expect(preset(page, 'Acme Delta')).toContainText('Cannot be imported: its bed is not a rectangle.');
  await expect(preset(page, 'Acme Delta').getByRole('button')).toHaveCount(0);
  await expect(preset(page, 'Beta Glow')).toContainText('Cannot be imported: it prints with resin.');
  const prusa = importer(page).getByRole('group', { name: 'PrusaSlicer' });
  await prusa.getByText('Files that could not be read: 1').click();
  await expect(prusa).toContainText('printer/Old.ini: the file is not UTF-8 text');

  await preset(page, 'Workshop Ender').getByRole('button', { name: 'Import' }).click();
  await expect(preset(page, 'Workshop Ender')).toContainText('Imported');
  await expect(preset(page, 'Workshop Ender').getByRole('button')).toHaveCount(0);
  await expect(row(page, 'Workshop Ender')).toContainText('From OrcaSlicer');
  await importer(page).getByRole('button', { name: 'Close' }).click();
  await expect(importer(page)).toBeHidden();

  await settings(page).getByLabel('Printer', { exact: true }).selectOption({ label: 'Workshop Ender' });
  await expect(fits(page)).toContainText('Default, not calibrated');
  await expect(fits(page)).toContainText(
    'With PLA, this printer uses the default fit table of the Bambu Lab P1S until you calibrate it.',
  );
  await expect(fits(page).getByRole('row', { name: 'Sliding' })).toContainText('0.20 mm per side');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a printer changed in the slicer can be brought up to date', async ({ page }) => {
  const { errors } = await open(page);
  await openImport(page);
  await preset(page, 'Workshop Ender').getByRole('button', { name: 'Import' }).click();
  await expect(row(page, 'Workshop Ender')).toContainText('220 × 220 × 245 mm');

  await page.evaluate(async () => {
    const mock = window.__acwMockCore!;
    const slicers = await mock.invoke('printers_scan', {});
    const profile = slicers[0]!.presets[0]!.profile!;
    profile.build_volume.z_mm = 300;
    profile.usable.height_mm = 300;
    mock.installSlicers(slicers);
  });
  await importer(page).getByRole('button', { name: 'Look again' }).click();
  await preset(page, 'Workshop Ender').getByRole('button', { name: 'Update' }).click();
  await expect(row(page, 'Workshop Ender')).toHaveCount(1);
  await expect(row(page, 'Workshop Ender')).toContainText('220 × 220 × 300 mm');
  await expect(preset(page, 'Workshop Ender')).toContainText('Imported');
  expect(errors).toEqual([]);
});

test('an imported printer becomes the default and is removed only after a question', async ({ page }) => {
  const { errors } = await open(page);
  await openImport(page);
  await preset(page, 'Beta Mini').getByRole('button', { name: 'Import' }).click();
  await importer(page).getByRole('button', { name: 'Close' }).click();
  const mine = row(page, 'Beta Mini');
  await mine.getByRole('button', { name: 'Use for new projects' }).click();
  await expect(mine).toContainText('For new projects');
  await expect(row(page, 'Bambu Lab P1S')).not.toContainText('For new projects');
  // The fit tables follow the default printer until one is picked.
  await expect(settings(page).getByLabel('Printer', { exact: true })).toHaveValue('user-prusaslicer');

  await mine.getByRole('button', { name: 'Remove…' }).click();
  await expect(mine).toContainText('Its calibrated fit tables go too.');
  await mine.getByRole('button', { name: 'Cancel' }).click();
  await expect(mine).not.toContainText('Its calibrated fit tables go too.');
  await expect(list(page).getByRole('listitem')).toHaveCount(3);

  // With the wizard open for it, removing the printer closes the wizard.
  await settings(page).getByRole('button', { name: 'Calibrate…' }).click();
  const wizard = settings(page).getByRole('region', { name: 'Calibration', exact: true });
  await expect(wizard).toBeVisible();
  await mine.getByRole('button', { name: 'Remove…' }).click();
  await mine.getByRole('button', { name: 'Remove', exact: true }).click();
  await expect(list(page).getByRole('listitem')).toHaveCount(2);
  await expect(wizard).toBeHidden();
  await expect(row(page, 'Bambu Lab P1S')).toContainText('For new projects');
  await expect(settings(page).getByLabel('Printer', { exact: true })).toHaveValue('bambu-lab-p1s');
  expect(errors).toEqual([]);
});

test('a new project starts with the picked printer, and an open one can be made for it (F-800)', async ({ page }) => {
  const { errors } = await open(page);
  await openImport(page);
  await preset(page, 'Beta Mini').getByRole('button', { name: 'Import' }).click();
  await preset(page, 'Workshop Ender').getByRole('button', { name: 'Import' }).click();
  await row(page, 'Beta Mini').getByRole('button', { name: 'Use for new projects' }).click();
  await expect(row(page, 'Beta Mini')).toContainText('For new projects');
  await settings(page).getByRole('button', { name: 'Close settings' }).click();

  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/bracket'));
  await page.getByRole('button', { name: 'New project…' }).click();
  await makeEmpty(page);
  // The dialog has a banner of its own until it closes.
  await expect(page.getByRole('dialog', { name: 'New project' })).toBeHidden();
  await expect(page.getByRole('banner')).toContainText('bracket');
  const line = page.locator('[data-target-line="viewport"]');
  await expect(line).toHaveText('Made for Beta Mini 0.25 nozzle · 0.25 mm nozzle · PLA · Standard plate');

  await line.click();
  const picker = page.getByRole('dialog', { name: /made for/ });
  await picker.getByLabel('Printer').selectOption({ label: 'Workshop Ender' });
  await picker.getByRole('button', { name: 'Change', exact: true }).click();
  await expect(line).toHaveText('Made for Workshop Ender · 0.4 mm brass nozzle · PLA · Standard plate');
  expect(errors).toEqual([]);
});

test('a removal under way cannot be cancelled', async ({ page }) => {
  await open(page);
  await openImport(page);
  await preset(page, 'Workshop Ender').getByRole('button', { name: 'Import' }).click();
  await importer(page).getByRole('button', { name: 'Close' }).click();
  await page.evaluate(() => window.__acwMockCore?.slow('printers_remove', 400));
  const mine = row(page, 'Workshop Ender');
  await mine.getByRole('button', { name: 'Remove…' }).click();
  await mine.getByRole('button', { name: 'Remove', exact: true }).click();
  await expect(mine.getByRole('button', { name: 'Cancel' })).toBeDisabled();
  await expect(mine).toHaveCount(0);
});

test('without a slicer the import says so and can look again', async ({ page }) => {
  const { errors } = await open(page);
  await page.evaluate(() => window.__acwMockCore?.installSlicers([]));
  await openPrinters(page);
  await settings(page).getByRole('button', { name: 'Import from a slicer…' }).click();
  await expect(importer(page)).toContainText('Neither OrcaSlicer nor PrusaSlicer was found on this computer.');
  await page.evaluate(() =>
    window.__acwMockCore?.installSlicers([
      { slicer: 'prusaslicer', name: 'PrusaSlicer', presets: [], problems: [] },
    ]),
  );
  await importer(page).getByRole('button', { name: 'Look again' }).click();
  await expect(importer(page)).toContainText('No printer is set up in PrusaSlicer yet.');
  expect(errors).toEqual([]);
});

test('a preset that is gone by the time of the import says why', async ({ page }) => {
  await open(page);
  await openImport(page);
  await page.evaluate(() => window.__acwMockCore?.installSlicers([]));
  await preset(page, 'Workshop Ender').getByRole('button', { name: 'Import' }).click();
  // It says so where the click was, and until the next look.
  await expect(preset(page, 'Workshop Ender').getByRole('alert')).toContainText(
    'The slicer is no longer on this computer. Look again.',
  );
  await expect(list(page).getByRole('listitem')).toHaveCount(2);
  await importer(page).getByRole('button', { name: 'Look again' }).click();
  await expect(settings(page).getByRole('alert')).toHaveCount(0);
});

test('a printer that cannot be read shows why and can only be removed', async ({ page }) => {
  await open(page);
  await page.evaluate(() => window.__acwMockCore?.breakPrinter('user-old', 'missing field `vendor`'));
  await openPrinters(page);
  const broken = row(page, 'user-old');
  await expect(broken).toContainText('This printer cannot be read from the library database: missing field `vendor`');
  await expect(broken.getByRole('button')).toHaveText(['Remove…']);
  await broken.getByRole('button', { name: 'Remove…' }).click();
  await broken.getByRole('button', { name: 'Remove', exact: true }).click();
  await expect(broken).toHaveCount(0);
});

test('without the library the built-in printers show and nothing can be imported', async ({ page }) => {
  await open(page);
  await page.evaluate(() =>
    window.__acwMockCore?.closeLibrary({ code: 'library', detail: 'the library is from a newer version of the app' }),
  );
  await openImport(page);
  await expect(settings(page).getByRole('alert').first()).toContainText('so the built-in printers show');
  await expect(list(page).getByRole('listitem')).toHaveCount(2);
  await expect(preset(page, 'Workshop Ender').getByRole('button', { name: 'Import' })).toBeDisabled();
});

test.describe('in German', () => {
  test.use({ locale: 'de-DE' });

  test('sizes and refusals show in the UI language', async ({ page }) => {
    await page.goto('/');
    const dialog = page.getByRole('dialog', { name: 'Einstellungen' });
    await page.getByRole('button', { name: 'Einstellungen', exact: true }).click();
    await dialog.getByRole('button', { name: 'Drucker und Kalibrierung' }).click();
    await dialog.getByRole('button', { name: 'Aus einem Slicer importieren…' }).click();
    const region = dialog.getByRole('region', { name: 'Aus einem Slicer importieren' });
    await expect(region).toContainText('300 × 300 × 340,5 mm · 0,4-mm-Düse · Schichten 0,08 bis 0,28 mm');
    await expect(region).toContainText('Nicht importierbar: Sein Druckbett ist kein Rechteck.');
  });
});
