import { expect, test, type Page } from '@playwright/test';
import { historyRows, open, steps } from './app';

// The shopping list below the model (F-706, F-409, AC-09): what to print,
// what to buy, and the prices the user types in. The core counts, adds up
// and writes the files; its own tests are crates/acw-tools/tests/shopping.rs.

const bottom = (page: Page) => page.getByRole('region', { name: 'Checks and history' });
const table = (page: Page, name: string) => bottom(page).getByRole('table', { name });
const row = (page: Page, name: string | RegExp) => bottom(page).getByRole('row', { name });
const field = (page: Page, name: string) => bottom(page).getByRole('textbox', { name, exact: true });

async function openList(page: Page, name: string, tab = 'Shopping list') {
  const opened = await open(page);
  await page.evaluate((folder) => window.__acwMockCore!.invoke('project_open', { folder }), `/projects/${name}`);
  await expect(page.getByRole('banner')).toContainText(name);
  await page.getByRole('tab', { name: tab }).click();
  return opened;
}

/** The arguments of each `command` the window sent, without the revision. */
const sent = (page: Page, command: string) =>
  page.evaluate(
    (name) =>
      window.__acwMockCore!.calls
        .filter((c) => c.command === name)
        .map((c) => {
          const { based_on: _, ...args } = c.args as Record<string, unknown>;
          return args;
        }),
    command,
  );

/** The cells of the row called `name`, as they read. */
const cells = (page: Page, name: string | RegExp) => row(page, name).getByRole('cell');

test('the list has every part to print and everything to buy, counted', async ({ page }) => {
  const { errors, outside } = await openList(page, 'full-car');
  await expect(table(page, 'Printed parts').locator('tbody tr')).toHaveCount(30);
  await expect(cells(page, /^Motor mount/).first()).toHaveText('1');
  await expect(cells(page, /^Motor mount/).nth(1)).toHaveText('PLA');
  await expect(cells(page, /^Motor mount/).last()).toHaveText(/^\d+ min \d+ s$/);
  await expect(table(page, 'Printed parts').locator('tfoot')).toContainText(/Filament: PLA\s*392\.8 g/);

  await expect(table(page, 'Components').getByRole('rowheader')).toHaveText([
    'Hobbywing QuicRun 3652SL G2 4000KV',
    'Gens Ace Redline 2.0 2S 5000 mAh hardcase',
    'Hitec HS-422',
    'FlySky FS-iA6B',
  ]);
  const small = table(page, 'Screws, inserts and bearings');
  await expect(small.getByRole('rowheader')).toHaveText([
    /^M3 × 5\.7 heat insert/,
    /^M3 × 8 countersunk screw\s*ISO 10642$/,
    /^M3 × 10 screw\s*ISO 4762$/,
    /^608 bearing\s*$/,
  ]);
  await expect(small.locator('tbody tr td:nth-child(2)')).toHaveText(['12', '12', '16', '4']);
  // A click on a name shows it in the view, and where it goes.
  await small.getByRole('button', { name: '608 bearing' }).click();
  await expect(page.getByRole('region', { name: 'Selection' }).getByRole('listitem')).toHaveCount(4);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a part that stands four times counts four times with what it holds, and the count follows undo (AC-09)', async ({ page }) => {
  await openList(page, 'racer');
  await expect(cells(page, /^Wheel/).first()).toHaveText('4');
  await expect(table(page, 'Screws, inserts and bearings')).toHaveCount(0);
  const seat = { part: 'wheel', id: 'seat', kind: 'bearing_seat', size: '608', face: 'disc.end', at: [{ id: 'c', at_mm: [0, 0] }], intent: { reason: 'It runs on a bearing' } };
  const answer = await page.evaluate(async (input) => {
    const core = window.__acwMockCore!;
    const { slices } = await core.invoke('project_snapshot');
    const face = slices.parts.find((p) => p.id === 'wheel')!.features.find((f) => f.kind === 'extrude')!.id;
    return core.invoke('edit_call', { tool: 'add_hole', input: { ...input, face: `${face}.end` }, label: 'Seat', confirmed: false, based_on: slices.project!.revision });
  }, seat);
  expect(answer.result?.error ?? null).toBeNull();
  await expect(cells(page, /^608 bearing/).first()).toHaveText('4');
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(row(page, /^608 bearing/)).toHaveCount(0);
  await page.getByRole('button', { name: 'Redo' }).click();
  await expect(cells(page, /^608 bearing/).first()).toHaveText('4');
});

test('typed prices add up by the pack, each is one undo, and what has none is named', async ({ page }) => {
  await openList(page, 'hinges');
  const note = bottom(page).locator('[data-note="unpriced"]');
  await expect(note).toHaveText(/^Without a price: M3 × 5\.7 heat insert; M4 × 8\.1 heat insert; M3 screw, length not chosen; M4 screw, length not chosen; 608 bearing\.$/);

  await field(page, 'Price per pack of M3 × 5.7 heat insert').fill('6,50');
  await page.keyboard.press('Enter');
  await field(page, 'Pieces per pack of M3 × 5.7 heat insert').fill('3');
  await page.keyboard.press('Tab');
  // Four inserts take two packs of three.
  await expect(cells(page, /^M3 × 5\.7 heat insert/).last()).toHaveText('13.00');
  await expect(cells(page, /^M3 × 5\.7 heat insert/).last()).toHaveAttribute('title', 'Packs to buy: 2');
  await field(page, 'Supplier of 608 bearing').fill('  The shop round the corner ');
  await field(page, 'Price per pack of 608 bearing').fill('1.2');
  await page.keyboard.press('Enter');
  await expect(bottom(page).getByText('To buy: €14.20')).toBeVisible();
  await expect(note).toHaveText(/^Without a price: M4 × 8\.1 heat insert; M3 screw, length not chosen; M4 screw, length not chosen\.$/);
  await expect(field(page, 'Price per pack of 608 bearing')).toHaveValue('1.20');
  expect(await sent(page, 'edit_call')).toEqual([
    { tool: 'set_prices', input: { items: [{ item: 'heat_insert.M3x5.7', price: 6.5 }] }, label: 'Price of M3 × 5.7 heat insert' },
    { tool: 'set_prices', input: { items: [{ item: 'heat_insert.M3x5.7', price: 6.5, pack_count: 3 }] }, label: 'Price of M3 × 5.7 heat insert' },
    { tool: 'set_prices', input: { items: [{ item: 'bearing.608', supplier: 'The shop round the corner' }] }, label: 'Price of 608 bearing' },
    { tool: 'set_prices', input: { items: [{ item: 'bearing.608', supplier: 'The shop round the corner', price: 1.2 }] }, label: 'Price of 608 bearing' },
  ]);

  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(field(page, 'Price per pack of 608 bearing')).toHaveValue('');
  await expect(field(page, 'Supplier of 608 bearing')).toHaveValue('The shop round the corner');
  await expect(bottom(page).getByText('To buy: €13.00')).toBeVisible();
  // An empty field takes the price back.
  await field(page, 'Price per pack of M3 × 5.7 heat insert').fill('');
  await page.keyboard.press('Enter');
  await expect(cells(page, /^M3 × 5\.7 heat insert/).last()).toHaveText('–');
  await expect(bottom(page).getByText('To buy: €0.00')).toBeVisible();
});

test('a price that cannot be read stays with the reason, and Escape puts back what is noted', async ({ page }) => {
  await openList(page, 'hinges');
  const price = field(page, 'Price per pack of 608 bearing');
  for (const wrong of ['cheap', '-1', '1.234', '1,000.50', '2000000']) {
    await price.fill(wrong);
    await page.keyboard.press('Enter');
    await expect(price).toHaveAttribute('aria-invalid', 'true');
    await expect(bottom(page).getByRole('alert')).toHaveText('Type a price such as 4.35, up to 1,000,000.');
    await expect(price).toHaveValue(wrong);
  }
  await page.keyboard.press('Escape');
  await expect(price).toHaveValue('');
  await expect(bottom(page).getByRole('alert')).toHaveCount(0);
  const pack = field(page, 'Pieces per pack of 608 bearing');
  await pack.fill('0');
  await expect(bottom(page).getByRole('alert')).toHaveText('Type a whole number, 1 to 100,000.');
  // The same number again is no edit.
  await pack.fill('1');
  await page.keyboard.press('Enter');
  await expect(pack).toHaveAttribute('aria-invalid', 'false');
  expect(await sent(page, 'edit_call')).toEqual([]);
});

test('the list is exported as CSV and as Excel, and the history has it', async ({ page }) => {
  const { errors } = await openList(page, 'hinges');
  await bottom(page).getByRole('combobox', { name: 'Currency' }).selectOption('CHF');
  await expect(bottom(page).getByText('To buy: CHF')).toBeVisible();
  await bottom(page).getByRole('button', { name: 'Export CSV' }).click();
  await expect(bottom(page).getByText('Saved exports/shopping-list.csv (7 kB)')).toBeVisible();
  // From the palette it opens the tab, which says how it went.
  await page.getByRole('tab', { name: 'Checks' }).click();
  await page.keyboard.press('Control+k');
  await page.keyboard.type('shopping list as Excel');
  await page.keyboard.press('Enter');
  await expect(bottom(page).getByText('Saved exports/shopping-list.xlsx (7 kB)')).toBeVisible();
  await bottom(page).getByRole('button', { name: 'Show in folder' }).click();
  expect(await sent(page, 'export_show')).toEqual([{ file: 'exports/shopping-list.xlsx' }]);
  expect(await sent(page, 'export_call')).toEqual([
    { tool: 'export_shopping_list', input: { format: 'csv', language: 'en' }, label: 'Export the shopping list as CSV' },
    { tool: 'export_shopping_list', input: { format: 'xlsx', language: 'en' }, label: 'Export the shopping list as Excel' },
  ]);
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(steps(page)).toHaveText(['Exported the shopping list as Excel', 'Exported the shopping list as CSV', 'Currency of the prices: CHF']);
  await expect(historyRows(page).first()).toContainText('shopping-list.xlsx');
  expect(errors).toEqual([]);
});

test('threads without a screw and parts without grams are said below the total', async ({ page }) => {
  await openList(page, 'hinges');
  await expect(cells(page, /^M3 screw, length not chosen/).first()).toHaveText('4');
  await expect(bottom(page).getByText('Screws M3 without a length: 4. Their threads are there, and no screw is in the model.')).toBeVisible();
  await page.evaluate(() => window.__acwMockCore!.invoke('project_open', { folder: '/projects/workshop' }));
  await expect(cells(page, /^Cover/).nth(2)).toHaveText('no shape yet');
});

test("the slicer's print times count for each piece, and one that is missing is named", async ({ page }) => {
  const sliceAs = (says: 'numbers' | 'waits' | { code: 'no_printer'; slicer: string; detail: null }) =>
    page.evaluate((how) => window.__acwMockCore?.sliceAs(how), says);
  const { errors } = await openList(page, 'racer');
  const printed = table(page, 'Printed parts');
  await expect(cells(page, /^Wheel/).first()).toHaveText('4');
  await expect(cells(page, /^Wheel/).nth(4)).toHaveText('4 h 1 min');
  await expect(cells(page, /^Wheel/).last()).toHaveText('16 h 5 min');
  await expect(printed.locator('[data-sum="time"]')).toHaveText(/^Print time of all parts\s*\d+ h \d+ min$/);
  await sliceAs('waits');
  await expect(cells(page, /^Wheel/).last()).toHaveText('being worked out…');
  await expect(printed.locator('[data-sum="time"]')).toHaveCount(0);
  await expect(bottom(page).getByText('print time is missing')).toHaveCount(0);
  await sliceAs({ code: 'no_printer', slicer: 'Bambu Studio', detail: null });
  await expect(cells(page, /^Wheel/).last()).toHaveText('not known');
  await expect(cells(page, /^Wheel/).last()).toHaveAttribute('title', 'No print time: Bambu Studio has no preset for this printer and nozzle.');
  await expect(bottom(page).getByText('The print time is missing for 4 of the parts. It comes from your slicer, once it has worked it out.')).toBeVisible();
  expect(errors).toEqual([]);
});

test('a project without parts says that there is nothing yet, and the project panel leads to the list', async ({ page }) => {
  const { errors } = await open(page);
  await page.evaluate(() => window.__acwMockCore!.invoke('project_create', { folder: '/projects/brand-new' }));
  await page.getByRole('complementary', { name: 'Project', exact: true }).getByRole('button', { name: 'Shopping list' }).click();
  await expect(page.getByRole('tab', { name: 'Shopping list' })).toHaveAttribute('aria-selected', 'true');
  await expect(bottom(page).getByText('Nothing to print or to buy yet.')).toBeVisible();
  await expect(bottom(page).getByRole('button', { name: 'Export CSV' })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('in German the prices are written with a comma, and the file is in German', async ({ page }) => {
  const { errors } = await openList(page, 'hinges');
  await page.keyboard.press('Control+k');
  await page.keyboard.type('Deutsch');
  await page.keyboard.press('Enter');
  const german = page.getByRole('region', { name: 'Prüfungen und Verlauf' });
  await german.getByRole('textbox', { name: 'Preis je Packung von Kugellager 608', exact: true }).fill('1.5');
  await page.keyboard.press('Enter');
  await expect(german.getByRole('textbox', { name: 'Preis je Packung von Kugellager 608', exact: true })).toHaveValue('1,50');
  await expect(german.getByText('Zu kaufen: 1,50 €')).toBeVisible();
  await german.getByRole('button', { name: 'Als CSV speichern' }).click();
  await expect(german.getByText('exports/shopping-list.csv gespeichert')).toBeVisible();
  expect((await sent(page, 'export_call'))[0]).toMatchObject({ input: { format: 'csv', language: 'de' } });
  expect(errors).toEqual([]);
});
