import { expect, test, type Page } from '@playwright/test';
import { historyRows, open } from './app';

// The form of a test piece (F-513): a small block round one hole or joint,
// printed before the whole part. The mocked core finds what goes onto the
// plate as crates/acw-tools/src/test_piece.rs does; cutting the block and
// the way from the print to the correction have tests of their own
// (workers/tests/test_cutout.py, crates/acw-app/tests/print_test_piece.rs).

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const prints = (page: Page) => panel(page).getByRole('region', { name: 'Prints' });
const form = (page: Page) => page.getByRole('dialog', { name: 'Print a test piece' });
const what = (page: Page, part = 'Mount') => form(page).getByRole('combobox', { name: `Hole or joint of ${part}` });
const mate = (page: Page) => form(page).getByRole('combobox', { name: 'Goes together with' });
const button = (page: Page, name: string) => form(page).getByRole('button', { name, exact: true });

async function openHinges(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/hinges'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText('hinges');
  await panel(page).getByRole('button', { name: 'Mount', exact: true }).click();
  return opened;
}

const sent = (page: Page, command: string) =>
  page.evaluate((name) => window.__acwMockCore?.calls.filter((c) => c.command === name).map((c) => c.args) ?? [], command);

/** Adds the pins of a joint between the mount and the lid, as another window's edit would. */
const addPins = (page: Page, pins: [part: string, id: string, end: string][]) =>
  page.evaluate(async (all) => {
    const core = window.__acwMockCore!;
    for (const [part, id, end] of all) {
      const { slices } = await core.invoke('project_snapshot');
      const input = { part, id, face: 'plate.end', end, diameter_mm: 4, at: [{ id: 'p', at_mm: [10, 0] }], intent: 'Holds the lid' };
      await core.invoke('edit_call', { tool: 'add_pin', input, label: `Add ${id}`, based_on: slices.project!.revision });
    }
  }, pins);

test('a bearing’s seat is printed first, and what it shows corrects the part in one undo step', async ({ page }) => {
  const { errors, outside } = await openHinges(page);
  await prints(page).getByRole('button', { name: 'Print a test piece…' }).click();
  await expect(what(page)).toHaveValue('inserts');
  await what(page).selectOption({ label: 'Seat' });
  await expect(form(page).getByRole('img', { name: 'The block cut out of Mount, as it lies on the plate' })).toBeVisible();
  await expect(form(page)).toContainText('Seat of Mount');
  await expect(form(page)).toContainText('32.1 × 32.1 × 10 mm');
  await expect(form(page)).toContainText('Bearing seat 608');
  await expect(form(page)).toContainText('Press the bearing in with your thumbs.');
  await expect(form(page).getByTestId('test-piece-time')).toHaveText('13 min 44 s');
  await expect(mate(page)).toHaveCount(0);

  // The file opens in the slicer like a part's, and the form says what to pick there.
  await button(page, 'Open in Bambu Studio').click();
  await expect(form(page).getByText(/^Opened exports\/test-piece-seat-[0-9a-f]{8}-print\.3mf in Bambu Studio$/)).toBeVisible();
  await expect(form(page).getByText(/^In the slicer, pick the printer, filament and plate/)).toBeVisible();
  expect(await sent(page, 'export_call')).toEqual([
    { tool: 'export_test_piece', input: { part: 'mount', feature: 'seat', open: true }, label: 'Open a test piece of Seat in the slicer' },
  ]);

  // Its print is recorded, and asks how the seat fits, beside the print of the part.
  await button(page, 'I printed it').click();
  await expect(form(page)).toHaveCount(0);
  expect(await sent(page, 'edit_call')).toEqual([
    { tool: 'record_test_piece', input: { part: 'mount', feature: 'seat' }, label: 'Record a test piece of Seat', based_on: expect.any(Number) },
  ]);
  const record = prints(page).locator('[data-print="3"]');
  await expect(record).toBeFocused();
  await expect(record).toContainText('Test piece: Seat');
  await expect(record.locator('li[data-feature]')).toHaveCount(1);
  await expect(prints(page).locator('[data-print="1"]')).toContainText('Did it fit?');
  // The slicer has no test piece to work out any more.
  expect((await sent(page, 'test_piece')).at(-1)).toEqual({ choice: null });

  await record.locator('.answers label', { hasText: 'Too tight' }).click();
  await prints(page).getByRole('button', { name: 'Correct this part' }).click();
  await expect(prints(page).getByTestId('fit-corrected')).toHaveText('Corrected. Print another test piece or Mount, then report how it fits.');
  await expect(record).toContainText('Outdated');
  await page.getByRole('banner').getByRole('button', { name: 'Undo' }).click();
  await expect(record).not.toContainText('Outdated');
  await expect(prints(page).getByRole('region', { name: 'Correct the fit', exact: true })).toBeVisible();

  // The history tells it from a print of the part, and so does the table of records.
  const history = page.getByRole('region', { name: 'Checks and history' });
  await history.getByRole('tab', { name: 'History' }).click();
  await expect(historyRows(page).filter({ hasText: 'Test piece printed' })).toContainText('Mount');
  await expect(historyRows(page).filter({ hasText: 'Opened a test piece in Bambu Studio' })).toHaveCount(1);
  await page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name: 'Print prep' }).click();
  await page.getByRole('tab', { name: 'Print records' }).click();
  await expect(page.locator('[data-record="3"]')).toContainText('test piece: Seat');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a picked hole has the button too, and only a hole or a joint does', async ({ page }) => {
  const { errors } = await openHinges(page);
  const feature = (name: RegExp) => panel(page).getByRole('listbox', { name: 'Features of Mount' }).getByRole('option', { name });
  const properties = panel(page).getByRole('region', { name: 'Properties' });
  await feature(/^Vent/).click();
  await properties.getByRole('button', { name: 'Print a test piece…' }).click();
  await expect(what(page)).toHaveValue('vent');
  await expect(form(page)).toContainText('Put in what the hole is for.');
  await page.keyboard.press('Escape');
  await expect(form(page)).toHaveCount(0);
  await feature(/^Plate/).click();
  await expect(properties).toContainText('Plate');
  await expect(properties.getByRole('button', { name: 'Print a test piece…' })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('a joint has both sides on the plate, and the user can say which two go together', async ({ page }) => {
  await openHinges(page);
  await addPins(page, [['mount', 'sockets', 'hole'], ['lid', 'pegs', 'pin'], ['lid', 'posts', 'pin']]);
  await prints(page).getByRole('button', { name: 'Print a test piece…' }).click();
  await what(page).selectOption({ label: 'Sockets' });
  await expect(form(page).locator('figure')).toHaveCount(2);
  await expect(form(page).locator('figure').nth(1)).toContainText('Pegs of Lid');
  await mate(page).selectOption({ label: 'Posts of Lid' });
  await expect(form(page).locator('figure').nth(1)).toContainText('Posts of Lid');
  await expect(form(page)).toContainText('Push the pin into its hole.');
  await button(page, 'Save the file').click();
  await expect(form(page).getByText(/^Saved exports\/test-piece-sockets-/)).toBeVisible();
  expect(await sent(page, 'export_call')).toEqual([
    { tool: 'export_test_piece', input: { part: 'mount', feature: 'sockets', with: { part: 'lid', feature: 'posts' } }, label: 'Export a test piece of Sockets' },
  ]);
  // Another hole has no other side.
  await what(page).selectOption({ label: 'Vent' });
  await expect(mate(page)).toHaveCount(0);
  await expect(form(page).locator('figure')).toHaveCount(1);
  // The last file is not one of it, and not of what the form opens for next.
  const saved = form(page).getByText(/^Saved exports\//);
  await expect(saved).toHaveCount(0);
  await button(page, 'Save the file').click();
  await expect(saved).toContainText('test-piece-vent-');
  await page.keyboard.press('Escape');
  await panel(page).getByRole('button', { name: 'Lid', exact: true }).click();
  await prints(page).getByRole('button', { name: 'Print a test piece…' }).click();
  await expect(what(page, 'Lid')).toHaveValue('knob');
  await expect(button(page, 'Save the file')).toBeEnabled();
  await expect(saved).toHaveCount(0);
});

test('it says why there is no print time, and why there is no test piece', async ({ page }) => {
  await openHinges(page);
  await page.evaluate(() => window.__acwMockCore?.sliceAs('waits'));
  await prints(page).getByRole('button', { name: 'Print a test piece…' }).click();
  await expect(form(page)).toContainText('Print time: the slicer is working it out…');
  await page.evaluate(() => window.__acwMockCore?.sliceAs({ code: 'failed', slicer: 'OrcaSlicer', detail: 'exit 1' }));
  await expect(form(page)).toContainText('No print time: OrcaSlicer could not slice the plate.');

  // The part goes while the form is open.
  await page.evaluate(async () => {
    const core = window.__acwMockCore!;
    const { slices } = await core.invoke('project_snapshot');
    await core.invoke('edit_call', { tool: 'delete_part', input: { part: 'mount' }, label: 'Delete Mount', confirmed: true, based_on: slices.project!.revision });
  });
  await expect(form(page)).toContainText('This part has no hole and no joint to try.');
  await expect(button(page, 'I printed it')).toBeDisabled();
});
