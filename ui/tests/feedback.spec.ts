import { expect, test, type Page } from '@playwright/test';
import { called, open } from './app';

// Fit feedback (F-904, UI interaction 7, AC-17): each hole, seat and joint
// of a part's print gets Fits, Too tight or Too loose, and what does not
// fit brings a correction of the part or of the fit table. The mocked core
// follows the rules of crates/acw-rules/src/feedback.rs; the tools and the
// whole flow have tests of their own (crates/acw-tools/tests/fit_feedback.rs,
// crates/acw-app/tests/feedback.rs).

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const prints = (page: Page) => panel(page).getByRole('region', { name: 'Prints' });
const report = (page: Page, part: string) => prints(page).getByRole('group', { name: `How the print of ${called(part)} fits` });
const row = (page: Page, feature: string) => prints(page).locator(`li[data-feature="${feature}"]`);
const answer = (page: Page, feature: string, fit: string) =>
  prints(page).getByRole('radiogroup', { name: `How ${feature} fits` }).getByRole('radio', { name: fit });
/** Clicks an answer, as a user does: the radio's label is the button. */
const say = (page: Page, feature: string, fit: string) => row(page, feature).locator('.answers label', { hasText: fit }).click();
const correction = (page: Page) => prints(page).getByRole('region', { name: 'Correct the fit', exact: true });
const option = (page: Page, place: 'this_part' | 'fit_table') => correction(page).locator(`[data-place="${place}"]`);
const corrected = (page: Page) => prints(page).getByTestId('fit-corrected');
const status = (page: Page, part: string) => panel(page).getByRole('listitem').filter({ has: page.getByRole('button', { name: called(part), exact: true }) }).locator('.status');
const undo = (page: Page) => page.getByRole('banner').getByRole('button', { name: 'Undo' });

async function openHinges(page: Page, part = 'mount') {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/hinges'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText('hinges');
  await panel(page).getByRole('button', { name: called(part), exact: true }).click();
  return opened;
}

const sent = (page: Page, command: string) =>
  page.evaluate((name) => window.__acwMockCore?.calls.filter((c) => c.command === name).map((c) => c.args) ?? [], command);

/** Marks the part in view as printed again. */
async function printAgain(page: Page) {
  await prints(page).getByRole('button', { name: 'Mark as printed…' }).click();
  await prints(page).getByRole('button', { name: 'Record' }).click();
}

test('a hole reported too tight is corrected in the part, and the reprint confirms the fit (AC-17)', async ({ page }) => {
  const { errors, outside } = await openHinges(page);
  await expect(report(page, 'mount')).toContainText('Did it fit?');
  await expect(row(page, 'inserts')).toContainText('heat-insert hole M3 · Ø 4.404 mm');
  await expect(row(page, 'seat')).toContainText('bearing seat 608');
  await expect(row(page, 'vent')).toContainText('plain hole · Ø 5.00 mm');
  await expect(correction(page)).toHaveCount(0);

  // One click is one report, and one undo step.
  await say(page, 'inserts', 'Too tight');
  await expect(answer(page, 'inserts', 'Too tight')).toBeChecked();
  // The answer takes the focus, and the window stays where it is.
  expect(await page.evaluate(() => [window.scrollY, document.scrollingElement?.scrollTop])).toEqual([0, 0]);
  // The measured size is optional; a word is no size, and is not sent.
  const measured = row(page, 'inserts').getByRole('textbox', { name: 'Measured size of inserts in mm' });
  await measured.fill('tight');
  await measured.press('Enter');
  await expect(measured).toHaveAttribute('aria-invalid', 'true');
  await measured.fill('3,9');
  await measured.press('Enter');
  await expect(measured).toHaveValue('3.90');
  await expect(measured).toHaveAttribute('aria-invalid', 'false');
  const said = { record: 1, fits: [{ feature: 'inserts', fit: 'too_tight' }] };
  expect(await sent(page, 'edit_call')).toEqual([
    { tool: 'report_fit', input: said, label: 'Report Inserts in Mount: Too tight', based_on: expect.any(Number) },
    {
      tool: 'report_fit',
      input: { record: 1, fits: [{ feature: 'inserts', fit: 'too_tight', measured_mm: 3.9 }] },
      label: 'Report Inserts in Mount: Too tight',
      based_on: expect.any(Number),
    },
  ]);

  // One hole is off, so the part is the better place; the table is offered too.
  await expect(option(page, 'this_part')).toContainText('Recommended');
  await expect(option(page, 'this_part')).toContainText('Inserts: Ø 4.404 → 4.504 mm');
  await expect(option(page, 'fit_table')).toContainText('It also changes Lid, and new projects start with it.');
  await expect(option(page, 'fit_table')).toContainText('Knob in Lid: Ø');
  await option(page, 'this_part').getByRole('button', { name: 'Correct this part' }).click();
  await expect(corrected(page)).toContainText('Corrected. Print Mount again, then report how it fits.');
  await expect(correction(page)).toHaveCount(0);

  // The old print is outdated and keeps what was said of the changed hole.
  const old = prints(page).locator('li[data-print="1"]');
  await expect(old).toContainText('Outdated');
  await expect(old).toContainText('Inserts: too tight, measured 3.90 mm');

  // The reprint fits: one click reports all that is still open.
  await printAgain(page);
  await expect(row(page, 'inserts')).toContainText('Ø 4.504 mm');
  await report(page, 'mount').getByRole('button', { name: 'Everything else fits' }).click();
  await expect(report(page, 'mount')).toContainText('Fit confirmed');
  await expect(status(page, 'mount')).toHaveAttribute('data-status', 'fit_confirmed');
  await expect(answer(page, 'seat', 'Fits').first()).toBeChecked();
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a corrected hole of another size takes no correction, and the checks say so', async ({ page }) => {
  const { errors } = await openHinges(page);
  await say(page, 'vent', 'Too tight');
  await option(page, 'this_part').getByRole('button', { name: 'Correct this part' }).click();
  await expect(corrected(page)).toContainText('Corrected.');
  const checks = page.getByRole('region', { name: 'Checks and history' }).getByRole('region', { name: called('mount'), exact: true });
  const note = checks.locator('li[data-check="correction"]');
  await expect(checks.locator('li[data-check="fits"]')).toBeVisible();
  await expect(note).toHaveCount(0);

  const resize = (diameter_mm: number) =>
    page.evaluate(async (size) => {
      const core = window.__acwMockCore!;
      const { project } = (await core.invoke('project_snapshot')).slices;
      const input = { part: 'mount', id: 'vent', set: { diameter_mm: size } };
      await core.invoke('edit_call', { tool: 'set_feature', input, label: 'Resize the vent', based_on: project!.revision });
    }, diameter_mm);
  await resize(8);
  await expect(note).toContainText('Correction not in use');
  await expect(note).toContainText('Vent was corrected from a print at 5.00 mm. At 8.00 mm it is drawn as designed. Print it to see how it fits.');
  await expect(note).toHaveAttribute('data-status', 'note');
  // A note holds no status.
  await expect(status(page, 'mount')).toHaveAttribute('data-status', 'checked');

  // Back at 5 mm the correction holds. Once a print at 8 mm was reported on,
  // the note goes: how that size fits is known.
  await undo(page).click();
  await expect(note).toHaveCount(0);
  await printAgain(page);
  await expect(row(page, 'vent')).toContainText('Ø 5.10 mm');
  await resize(8);
  await expect(note).toBeVisible();
  await printAgain(page);
  await expect(row(page, 'vent')).toContainText('Ø 8.00 mm');
  await say(page, 'vent', 'Fits');
  await expect(note).toHaveCount(0);
  await resize(5);
  await expect(row(page, 'vent')).toContainText('Ø 5.10 mm');
  expect(errors).toEqual([]);
});

test('two holes too tight correct the fit table, which names the parts to print again', async ({ page }) => {
  const { errors } = await openHinges(page);
  await say(page, 'inserts', 'Too tight');
  await say(page, 'seat', 'Too tight');
  await expect(option(page, 'fit_table')).toContainText('Recommended');
  await expect(correction(page).locator('[data-place]').first()).toHaveAttribute('data-place', 'fit_table');
  await expect(option(page, 'fit_table')).toContainText('The fit table of PLA on the Bambu Lab P1S');
  await option(page, 'fit_table').getByRole('button', { name: 'Correct the fit table' }).click();

  await expect(corrected(page)).toContainText('Corrected. Print Mount and Lid again, then report how it fits.');
  await expect(corrected(page)).toContainText('Knob in Lid: Ø');
  // The window sends which part; the core works the numbers out (AD-04).
  expect(await sent(page, 'fit_table_correct')).toEqual([
    { part: 'mount', label: 'Correct the fit table', based_on: expect.any(Number) },
  ]);
  for (const part of ['mount', 'lid']) {
    await panel(page).getByRole('button', { name: called(part), exact: true }).click();
    await expect(prints(page).locator('li[data-print]').first()).toContainText('Outdated');
    // What to print again stays with the part that was corrected.
    await expect(corrected(page)).toHaveCount(part === 'mount' ? 1 : 0);
  }

  // The library keeps the table: Settings says where it comes from, and an
  // undo in the project leaves it there, ready to use again.
  const checks = page.getByRole('region', { name: 'Checks and history' }).getByRole('region', { name: 'Mount', exact: true });
  await expect(checks.locator('li[data-check="fits"]')).toContainText('Corrected fits');
  await undo(page).click();
  await expect(checks.locator('li[data-check="fits"]')).toContainText('The table that your prints corrected is ready to use.');
  await checks.getByRole('button', { name: 'Use corrected fits' }).click();
  await expect(checks.locator('li[data-check="fits"]')).toContainText('Print the fit coupon to measure its other values too.');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const settings = page.getByRole('dialog', { name: 'Settings' });
  await settings.getByRole('button', { name: 'Printers and calibration' }).click();
  await expect(settings.getByRole('region', { name: 'Fit table' })).toContainText('Corrected from prints');
  expect(errors).toEqual([]);
});

test('a click on a hole in the view finds its row, and the next step leads to the form (F-906)', async ({ page }) => {
  const { errors } = await openHinges(page);
  // The row's name shows the hole in the view, and so selects its faces.
  await row(page, 'seat').getByRole('button', { name: 'Seat' }).click();
  await expect(row(page, 'seat')).toHaveAttribute('aria-current', 'true');
  await expect(row(page, 'inserts')).toHaveAttribute('aria-current', 'false');
  // The view frames the seat, so a click in its middle hits it.
  await panel(page).getByRole('button', { name: 'Mount', exact: true }).click();
  await expect(row(page, 'seat')).toHaveAttribute('aria-current', 'false');
  await page.getByRole('main').locator('canvas').click();
  await expect(page.getByRole('region', { name: 'Selection' })).toContainText('Mount: seat[c].wall');
  await expect(row(page, 'seat')).toHaveAttribute('aria-current', 'true');

  await page.keyboard.press('Control+K');
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  await palette.getByRole('combobox').fill('not reported yet fits');
  await page.keyboard.press('Enter');
  await expect(report(page, 'mount')).toContainText('Fit confirmed');
  // One undo takes the whole report back.
  await undo(page).click();
  await expect(report(page, 'mount')).not.toContainText('Fit confirmed');
  await expect(status(page, 'mount')).toHaveAttribute('data-status', 'printed');
  expect(errors).toEqual([]);
});

test('a print in another material cannot be reported on, and says so', async ({ page }) => {
  const { errors } = await openHinges(page);
  await expect(report(page, 'mount')).toBeVisible();
  await page.evaluate(async () => {
    const core = window.__acwMockCore;
    const { project } = (await core!.invoke('project_snapshot')).slices;
    const call = { tool: 'set_target', input: { material: 'petg' }, label: 'PETG', confirmed: true };
    await core!.invoke('edit_call', { ...call, based_on: project!.revision });
  });
  const print = prints(page).locator('li[data-print="1"]');
  await expect(print).toContainText('Made on another printer or in another material than Mount is made for now.');
  // The holes are drawn the same in both, so the print is not outdated.
  await expect(print).not.toContainText('Outdated');
  await expect(report(page, 'mount')).toHaveCount(0);
  await expect(status(page, 'mount')).toHaveAttribute('data-status', 'printed');
  await undo(page).click();
  await expect(report(page, 'mount')).toBeVisible();
  expect(errors).toEqual([]);
});

test('a part without holes by kind is confirmed as a whole, and a failed print asks nothing', async ({ page }) => {
  const { errors } = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/workshop'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await panel(page).getByRole('button', { name: 'Spur gear', exact: true }).click();
  await report(page, 'spur_gear').getByRole('button', { name: 'The part fits' }).click();
  await expect(report(page, 'spur_gear')).toContainText('Fit confirmed');
  expect(await sent(page, 'edit_call')).toEqual([
    { tool: 'report_fit', input: { record: 1, fits: [] }, label: 'Report that Spur gear fits', based_on: expect.any(Number) },
  ]);

  await panel(page).getByRole('button', { name: 'Motor mount', exact: true }).click();
  await prints(page).getByRole('button', { name: 'Mark as printed…' }).click();
  await prints(page).getByRole('radio', { name: 'Failed' }).check();
  await prints(page).getByRole('button', { name: 'Record' }).click();
  await expect(prints(page).locator('li[data-print="2"]')).toBeVisible();
  await expect(report(page, 'motor_mount')).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('a part that broke after the report keeps what was said of its fits (F-907, F-904)', async ({ page }) => {
  const { errors } = await openHinges(page);
  await say(page, 'inserts', 'Too tight');
  await expect(option(page, 'this_part')).toBeVisible();
  const record = prints(page).locator('li[data-print="1"]');
  await record.getByRole('button', { name: 'Something is wrong with it…' }).click();
  await prints(page).getByRole('radio', { name: 'Broke elsewhere' }).check();
  await prints(page).getByRole('button', { name: 'Save' }).click();
  await expect(record).toHaveAttribute('data-result', 'failed');
  await expect(answer(page, 'inserts', 'Too tight')).toBeChecked();
  await expect(option(page, 'this_part').getByRole('button', { name: 'Correct this part' })).toBeVisible();
  expect(errors).toEqual([]);
});
