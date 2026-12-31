import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// The print dialog (F-807, F-810, AC-15): a part or a build plate as it will
// print, and Start, which hands it to Bambu Connect. The mocked core stands
// in for the slicer; slicing, the picture and the hand-over have tests of
// their own (crates/acw-print/tests/slice.rs, crates/acw-picture,
// crates/acw-app/tests/print_time.rs). Bambu Connect itself needs a printer.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const bar = (page: Page) => page.getByRole('toolbar', { name: 'Print prep tools' });
const dialog = (page: Page) => page.getByRole('dialog', { name: /^Print / });
const button = (page: Page, name: string) => dialog(page).getByRole('button', { name, exact: true });
const start = (page: Page) => button(page, 'Start in Bambu Connect');

async function openPrep(page: Page, project: string, part: string) {
  const opened = await open(page);
  await page.evaluate((name) => window.__acwMockCore?.pickFolder(`/projects/${name}`), project);
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText(project);
  await page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name: 'Print prep' }).click();
  await panel(page).locator(`[data-action="prep.part.${part}"]`).click();
  return opened;
}

const sent = (page: Page, command: string) =>
  page.evaluate((name) => window.__acwMockCore?.calls.filter((c) => c.command === name).map((c) => c.args) ?? [], command);

/** Something of `part` hangs over at 60 degrees from now on, and the user prints it with supports. */
async function hangsOver(page: Page, part: string) {
  await page.evaluate(async (of) => {
    const core = window.__acwMockCore!;
    const { slices } = await core.invoke('project_snapshot');
    const others = slices.checks!.find((row) => row.part === of)!.results.filter(({ check }) => check !== 'overhang');
    core.checkAs(of, [{ check: 'overhang', status: 'warn', angle_deg: 60, limit_deg: 45, faces: ['base.side[front]'] }, ...others]);
    await core.invoke('edit_call', { tool: 'accept_warning', input: { part: of, check: 'overhang' }, label: 'Accept', based_on: slices.project!.revision });
  }, part);
}

for (const colorScheme of ['light', 'dark'] as const) {
  test.describe(`in the ${colorScheme} theme`, () => {
    test.use({ colorScheme });

    test('shows what will print, and only Start hands it to Bambu Connect', async ({ page }, info) => {
      const { errors, outside } = await openPrep(page, 'enclosure', 'lid');
      await bar(page).getByRole('button', { name: 'Print…', exact: true }).click();
      await expect(dialog(page)).toHaveAccessibleName('Print Lid');
      await expect(dialog(page).getByRole('img', { name: 'Lid on the plate, as the sliced file prints it' })).toBeVisible();
      // F-810: the plate, the filament and the nozzle.
      for (const fact of ['Bambu Lab P1S', '0.4 mm nozzle', 'PETG', 'Textured PEI']) await expect(dialog(page)).toContainText(fact);
      await expect(dialog(page).getByTestId('print-time')).toHaveText(/\d+ min/);
      await expect(dialog(page)).toContainText('The app cannot see your printer.');
      await page.screenshot({ path: info.outputPath(`print-dialog-${colorScheme}.png`) });
      expect(await sent(page, 'export_call')).toEqual([]);

      await start(page).click();
      await expect(dialog(page).getByTestId('print-sent')).toContainText('Bambu Connect has the print.');
      await page.screenshot({ path: info.outputPath(`print-sent-${colorScheme}.png`) });
      expect(await sent(page, 'export_call')).toEqual([
        { tool: 'start_print', input: { part: 'lid', job: expect.stringMatching(/^[0-9a-f]{16}$/) }, label: 'Send Lid to Bambu Connect' },
      ]);
      await button(page, 'Show in folder').click();
      expect(await sent(page, 'export_show')).toEqual([{ file: expect.stringMatching(/^exports\/Lid-[0-9a-f]{8}-print\.gcode\.3mf$/) }]);

      // F-903: and then it records the print. Nothing is left to start.
      await dialog(page).getByRole('button', { name: /^Record the print/ }).click();
      await expect(dialog(page)).toHaveCount(0);
      await expect(page.getByRole('button', { name: 'Record', exact: true })).toBeVisible();
      expect((await sent(page, 'print_dialog')).at(-1)).toEqual({ of: null });
      expect(errors).toEqual([]);
      expect(outside).toEqual([]);
    });
  });
}

test('without Bambu Connect it says what to install, and finds it once it is there', async ({ page }) => {
  await openPrep(page, 'enclosure', 'lid');
  await page.evaluate(() => window.__acwMockCore?.installConnect(false));
  await bar(page).getByRole('button', { name: 'Print…', exact: true }).click();
  await expect(dialog(page).getByTestId('no-connect')).toContainText('It is a free program by Bambu Lab, for Windows and macOS');
  await expect(dialog(page).getByTestId('print-time')).toBeVisible();
  await expect(start(page)).toBeDisabled();
  await button(page, 'Get Bambu Connect…').click();
  expect(await sent(page, 'connect_page')).toHaveLength(1);
  await page.evaluate(() => window.__acwMockCore?.installConnect(true));
  await button(page, 'Look again').click();
  await expect(dialog(page).getByTestId('no-connect')).toHaveCount(0);
  await expect(start(page)).toBeEnabled();

  // It is gone again as Start is clicked: the file stays, and the dialog says how it gets there.
  await page.evaluate(() => window.__acwMockCore?.installConnect(false));
  await start(page).click();
  await expect(dialog(page).getByTestId('print-sent')).toContainText('Bambu Connect did not open it');
});

test('waits for the slicer, says why it made nothing, and tries again', async ({ page }) => {
  await openPrep(page, 'enclosure', 'lid');
  await page.evaluate(() => window.__acwMockCore?.sliceAs('waits'));
  await bar(page).getByRole('button', { name: 'Print…', exact: true }).click();
  await expect(dialog(page)).toContainText('The slicer is preparing the print…');
  await expect(start(page)).toBeDisabled();
  await page.evaluate(() => window.__acwMockCore?.sliceAs({ code: 'no_presets', slicer: 'Bambu Studio', detail: null }));
  await expect(dialog(page)).toContainText('Bambu Studio has no presets yet.');
  // What the slicer itself says of a plate it refuses is on show, not in a tooltip.
  await page.evaluate(() => window.__acwMockCore?.sliceAs({ code: 'failed', slicer: 'OrcaSlicer', detail: 'G-code conflicts detected' }));
  await expect(dialog(page)).toContainText('OrcaSlicer could not slice it.');
  await expect(dialog(page)).toContainText('G-code conflicts detected');
  await page.evaluate(() => window.__acwMockCore?.sliceAs('numbers'));
  await expect(start(page)).toBeEnabled();
  await page.keyboard.press('Escape');
  await expect(dialog(page)).toHaveCount(0);

  // PrusaSlicer writes no file that Bambu Connect takes.
  await page.evaluate(() => window.__acwMockCore?.installApps(['prusaslicer']));
  await bar(page).getByRole('button', { name: 'Print…', exact: true }).click();
  await expect(dialog(page)).toContainText('the app needs Bambu Studio or OrcaSlicer');
  await page.evaluate(() => window.__acwMockCore?.installApps(['prusaslicer', 'orcaslicer']));
  await button(page, 'Try again').click();
  await expect(start(page)).toBeEnabled();
});

test('says plainly when what hangs over has no supports in the print (F-510)', async ({ page }, info) => {
  await openPrep(page, 'enclosure', 'lid');
  await hangsOver(page, 'lid');
  await bar(page).getByRole('button', { name: 'Print…', exact: true }).click();
  await expect(start(page)).toBeEnabled();
  const bare = dialog(page).locator('[data-bare]');
  await expect(dialog(page)).toContainText('2.4 g');
  await expect(bare).toHaveCount(0);
  await page.evaluate(() => window.__acwMockCore?.sliceAs('bare'));
  await expect(bare).toHaveText('The slicer put no supports under what hangs over. The part prints in the air there and can sag.');
  // It is the user's print: they may start it all the same.
  await expect(start(page)).toBeEnabled();
  await page.screenshot({ path: info.outputPath('bare.png') });
});

test('a change of the model while the dialog is open makes another job', async ({ page }) => {
  await openPrep(page, 'enclosure', 'lid');
  await bar(page).getByRole('button', { name: 'Print…', exact: true }).click();
  await start(page).click();
  await expect(dialog(page).getByTestId('print-sent')).toBeVisible();
  const time = await dialog(page).getByTestId('print-time').textContent();
  await page.evaluate(async () => {
    const core = window.__acwMockCore!;
    const { slices } = await core.invoke('project_snapshot');
    await core.invoke('edit_call', { tool: 'set_feature', input: { part: 'lid', id: 'plate', set: { distance_mm: 12 } }, label: 'Thicker', based_on: slices.project!.revision });
  });
  // What went to Bambu Connect is not what shows now.
  await expect(dialog(page).getByTestId('print-sent')).toHaveCount(0);
  await expect(dialog(page).getByTestId('print-time')).not.toHaveText(time!);
});

test('a build plate prints from its bar', async ({ page }) => {
  await openPrep(page, 'racer', 'wheel');
  await bar(page).getByRole('button', { name: 'Plate', exact: true }).click();
  const plate = page.getByRole('main').getByRole('region', { name: 'Plate 1', exact: true });
  await plate.getByRole('button', { name: 'Print plate…' }).click();
  await expect(dialog(page)).toHaveAccessibleName('Print Plate 1');
  await start(page).click();
  await expect(dialog(page).getByTestId('print-sent')).toBeVisible();
  expect(await sent(page, 'export_call')).toEqual([
    { tool: 'start_print', input: { plate: 1, job: expect.stringMatching(/^[0-9a-f]{16}$/) }, label: 'Send Plate 1 to Bambu Connect' },
  ]);
  await dialog(page).getByRole('button', { name: /^Record the print/ }).click();
  await expect(panel(page).getByRole('button', { name: 'Record', exact: true })).toBeVisible();
});
