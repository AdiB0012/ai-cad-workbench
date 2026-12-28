import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// The component library (F-400, F-402; docs/architecture.md, "Component
// library"), a view of its own: the built-in motors, servos and batteries
// show to be read, with what nobody has measured said once; the form opens
// on Edit, New component and Copy, and does not drop what was typed without
// a question.

const library = (page: Page) => page.getByRole('dialog', { name: 'Component library' });
const group = (page: Page, name: string) => library(page).getByRole('group', { name, exact: true });
const list = (page: Page) => library(page).getByRole('navigation', { name: 'Components' });
const entry = (page: Page, name: string) => list(page).getByRole('listitem').filter({ hasText: name });
const search = (page: Page) => list(page).getByRole('textbox', { name: 'Search the library' });
const button = (page: Page, name: string) => library(page).getByRole('button', { name, exact: true });
const title = (page: Page) => library(page).locator('#component-title');
const size = (page: Page, name: string) => library(page).locator(`[data-size="${name}"]`);
const question = (page: Page, name: RegExp) => library(page).getByRole('group', { name });

async function openLibrary(page: Page) {
  await page.getByRole('banner').getByRole('button', { name: 'Component library' }).click();
  await expect(library(page)).toBeVisible();
}

const sent = (page: Page) =>
  page.evaluate(() => window.__acwMockCore?.calls.filter((c) => c.command.startsWith('components_')).map((c) => c.args));

test('a component shows to be read: the drawing, one line a size, and each source once', async ({ page }) => {
  const { errors, outside } = await open(page);
  await openLibrary(page);
  await expect(search(page)).toBeFocused();
  await expect(list(page).getByRole('list', { name: 'Brushless motors' }).getByRole('button')).toHaveText([
    /^\s*Hobbywing QuicRun 3652SL G2 4000KV\s*Ø36 × 52 mm\s*$/,
  ]);
  await expect(list(page).getByRole('list', { name: 'Batteries' }).getByRole('button')).toHaveCount(2);

  // The first one shows, with no field to fill in.
  await expect(title(page)).toHaveText('Hobbywing QuicRun 3652SL G2 4000KV');
  await expect(library(page).getByRole('textbox')).toHaveCount(1);
  await expect(library(page).getByRole('combobox')).toHaveCount(0);
  await expect(size(page, 'envelope')).toHaveText(/Body\s*Ø36 × 52 mm/);
  await expect(size(page, 'mount')).toHaveText(/Mounting holes\s*6 × M3, up to 5.5 mm deep\s*on a circle of 25.4 mm/);
  await expect(size(page, 'boss')).toHaveText(/Boss round the shaft\s*not known yet/);
  await expect(size(page, 'flange')).toHaveCount(0);
  const above = library(page).getByRole('img', { name: 'From above' });
  await expect(above.locator('.hole')).toHaveCount(6);
  await expect(above.locator('text')).toHaveText(['Ø36', 'Ø25.4']);
  await expect(library(page).getByRole('img', { name: 'From the side' }).locator('text')).toHaveText(['52', '15']);

  // What is left to measure stands there once, and so does the source.
  await expect(library(page).getByRole('note')).toHaveText(
    'Still to measure on your own part: body, boss round the shaft, shaft, and mounting holes. Confirm each size under Edit.',
  );
  await expect(library(page).getByText(/measure/i)).toHaveCount(2);
  const sources = library(page).getByRole('region', { name: 'Where the values come from' });
  await expect(sources).toContainText('User Manual, QuicRun 3652/3660 G2');
  await expect(sources).toContainText('Body, Shaft, Mounting holes, Weight, Electrical data. Checked 2026-12-24');
  await expect(library(page).getByText('User Manual')).toHaveCount(1);

  // A flat box has its views one below the other, and says that nothing holds it.
  await entry(page, 'Redline').getByRole('button').click();
  await expect(title(page)).toContainText('Gens Ace Redline');
  await expect(size(page, 'mount')).toHaveText(/Mounting holes\s*none/);
  expect(errors).toEqual([]);
  // A source is text: nothing loads from it.
  expect(outside).toEqual([]);
});

test('everything of a motor is in sight at a normal window size', async ({ page }) => {
  await open(page);
  await openLibrary(page);
  const box = await library(page).boundingBox();
  expect(box!.width).toBeGreaterThan(1300);
  expect(box!.height).toBeGreaterThan(800);
  // Only the list beside it is longer than the window.
  const scrolls = await library(page).evaluate((dialog) =>
    [...dialog.querySelectorAll(':not(nav *)')].filter((e) => e.scrollHeight > e.clientHeight + 1 && getComputedStyle(e).overflowY === 'auto').map((e) => e.className),
  );
  expect(scrolls).toEqual([]);
});

test('the search finds components by name and by category', async ({ page }) => {
  const { errors } = await open(page);
  await openLibrary(page);
  await search(page).fill('batteries');
  await expect(list(page).getByRole('button')).toHaveText([/Gens Ace/, /Panasonic/]);
  // The component beside it stays until another is picked; Enter takes the first.
  await expect(title(page)).toContainText('3652SL');
  await search(page).press('Enter');
  await expect(title(page)).toContainText('Gens Ace');
  await search(page).fill('turbine');
  await expect(list(page).getByRole('status')).toHaveText('No component matches.');
  await search(page).press('Enter');
  await expect(title(page)).toContainText('Gens Ace');
  await page.keyboard.press('Escape');
  await expect(library(page)).toHaveCount(0);

  // The window's own search finds a component too, and opens the library at it.
  await page.keyboard.press('Control+K');
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  await palette.getByRole('combobox').fill('hs-422');
  await expect(palette.getByRole('option').first()).toHaveText(/Hitec HS-422\s*Component library, Servos/);
  await page.keyboard.press('Enter');
  await expect(title(page)).toHaveText('Hitec HS-422');
  // It is still there the next time.
  await button(page, 'Close the component library').click();
  await openLibrary(page);
  await expect(title(page)).toHaveText('Hitec HS-422');
  expect(errors).toEqual([]);
});

test('a size the user measured is confirmed, and Restore takes it back', async ({ page }) => {
  const { errors } = await open(page);
  await openLibrary(page);
  await expect(button(page, 'Restore')).toHaveCount(0);
  await button(page, 'Edit').click();
  await expect(library(page).getByLabel('Maker')).toBeFocused();
  await expect(group(page, 'Body').getByLabel('Diameter')).toHaveValue('36');
  await expect(group(page, 'Body')).toContainText('Source: User Manual, QuicRun 3652/3660 G2');
  await expect(group(page, 'Shaft').getByLabel('Across the flat')).toHaveValue('2.8');
  await expect(button(page, 'Save')).toBeDisabled();

  // The boss gets the size the manual leaves out; the holes are as published.
  await group(page, 'Boss round the shaft').getByLabel('This part').selectOption('known');
  await expect(library(page).getByRole('alert')).toHaveText('The marked fields need a number.');
  await expect(button(page, 'Save')).toBeDisabled();
  // The other groups keep their sources and the drawing stays meanwhile.
  await expect(group(page, 'Body')).toContainText('Source: User Manual');
  await expect(library(page).getByRole('img', { name: 'From the side' })).toBeVisible();
  await group(page, 'Mounting holes').getByLabel('How many').fill('2.5');
  await group(page, 'Boss round the shaft').getByLabel('Diameter').fill('11,1');
  await group(page, 'Boss round the shaft').getByLabel('Height').fill('2');
  await expect(library(page).getByRole('alert')).toHaveText('The number of holes needs to be a whole number.');
  await group(page, 'Mounting holes').getByLabel('How many').fill('6');
  await group(page, 'Boss round the shaft').getByRole('checkbox').check();
  await group(page, 'Mounting holes').getByRole('checkbox').check();
  // A changed size loses its source before it is saved, and the drawing follows it.
  await group(page, 'Body').getByLabel('Length', { exact: true }).fill('53');
  await expect(group(page, 'Body')).toContainText('Entered by hand, with no source');
  await expect(library(page).getByRole('img', { name: 'From the side' }).locator('text')).toHaveText(['53', '15']);
  await button(page, 'Save').click();

  // Saved, it is there to read again, and the focus is on the way back into the form.
  await expect(button(page, 'Edit')).toBeFocused();
  await expect(library(page).getByRole('note')).toHaveText('Still to measure on your own part: body and shaft. Confirm each size under Edit.');
  await expect(size(page, 'boss')).toHaveText(/Boss round the shaft\s*Ø11.1 × 2 mm/);
  await expect(size(page, 'boss').getByRole('img', { name: 'measured on the real part' })).toHaveCount(1);
  await expect(size(page, 'envelope').getByRole('img')).toHaveCount(0);
  await expect(library(page).getByRole('region', { name: 'Where the values come from' })).toContainText('Entered by hand, with no source: Body');
  await expect(entry(page, '3652SL')).toContainText('Edited');
  expect(await sent(page)).toEqual([
    {
      id: 'hobbywing-quicrun-3652sl-g2',
      draft: expect.objectContaining({
        unknown: [],
        boss: { diameter_mm: 11.1, height_mm: 2, measured: true },
        mount: { holes: [{ thread: 'M3', pitch_circle_mm: 25.4, count: 6, depth_mm: 5.5 }], measured: true },
      }),
    },
  ]);

  await button(page, 'Restore').click();
  const ask = question(page, /Remove your edit of Hobbywing QuicRun/);
  await expect(ask.getByRole('button', { name: 'Cancel' })).toBeFocused();
  await ask.getByRole('button', { name: 'Cancel' }).click();
  await expect(ask).toHaveCount(0);
  await button(page, 'Restore').click();
  await ask.getByRole('button', { name: 'Restore' }).click();
  await expect(size(page, 'envelope')).toContainText('Ø36 × 52 mm');
  await expect(button(page, 'Edit')).toBeFocused();
  await expect(entry(page, '3652SL')).not.toContainText('Edited');
  expect(errors).toEqual([]);
});

test('a shock shows its two ends and how long it can be, and takes the size of its eyes once they are measured (ACW-244)', async ({ page }) => {
  const { errors, outside } = await open(page);
  await openLibrary(page);
  await expect(list(page).getByRole('list', { name: 'Shock absorbers' }).getByRole('button')).toHaveCount(2);
  for (const [name, count] of [['Ball joints', 1], ['Differentials', 1], ['Drive shafts', 2], ['Wheels and tyres', 2]] as const) {
    await expect(list(page).getByRole('list', { name }).getByRole('button')).toHaveCount(count);
  }
  await entry(page, 'King Off-Road').getByRole('button').click();
  await expect(size(page, 'span')).toHaveText(/110 mm from middle to middle, 75 mm pushed together/);
  // Nothing says what nobody has published of a shock that is whole.
  await expect(library(page)).not.toContainText('not known yet');

  // Of the other one the maker does not say how thick its eyes are.
  await entry(page, 'Bilstein').getByRole('button').click();
  await expect(size(page, 'eyes')).toHaveText(/not known yet/);
  await expect(library(page).getByRole('note').first()).toContainText('Still to measure on your own part');
  await button(page, 'Edit').click();
  // The form asks for what a shock has, and for nothing a motor has.
  await expect(group(page, 'Mounting holes')).toHaveCount(0);
  await expect(group(page, 'Shaft')).toHaveCount(0);
  const eyes = group(page, 'Eyes');
  await eyes.getByLabel('This part').selectOption('known');
  await eyes.getByLabel('Hole').fill('3');
  await eyes.getByLabel('Width of the ball').fill('5');
  await eyes.getByRole('checkbox').check();
  await expect(library(page).getByRole('img', { name: 'From above' }).locator('.hole')).toHaveCount(2);
  await button(page, 'Save').click();
  await expect(size(page, 'eyes')).not.toHaveText(/not known yet/);
  await expect(entry(page, 'Bilstein')).toContainText('Edited');
  const last = (await sent(page))!.at(-1) as { id: string; draft: { eyes: unknown; unknown: string[] } };
  expect(last.id).toBe('rc4wd-bilstein-sz-100');
  expect(last.draft.eyes).toMatchObject({ hole_mm: 3, width_mm: 5, measured: true });
  expect(last.draft.unknown).toEqual([]);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a component entered by hand joins the list', async ({ page }) => {
  const { errors } = await open(page);
  await openLibrary(page);
  await button(page, 'New component').click();
  await expect(title(page)).toHaveText('New component');
  await expect(library(page).getByRole('alert')).toHaveCount(0);
  await expect(list(page).locator('[aria-pressed="true"]')).toHaveCount(0);
  await expect(library(page).getByLabel('Model')).toBeFocused();
  await library(page).getByLabel('Model').fill('Outrunner 28');
  await group(page, 'Body').getByLabel('Diameter').fill('28');
  await group(page, 'Body').getByLabel('Length').fill('30');
  await group(page, 'Body').getByRole('checkbox').check();
  // Two pairs of holes, 16 and 19 mm apart.
  const holes = group(page, 'Mounting holes');
  await holes.getByLabel('This part').selectOption('known');
  await holes.getByLabel('Hole to opposite hole').fill('16');
  await holes.getByLabel('Deepest a screw may go').fill('4');
  await button(page, 'Add more holes').click();
  const second = group(page, 'Holes 2');
  await second.getByLabel('Hole to opposite hole').fill('19');
  await second.getByLabel('First hole at').fill('90');
  await second.getByLabel('Deepest a screw may go').fill('4');
  await expect(library(page).getByRole('img', { name: 'From above' }).locator('.hole')).toHaveCount(4);
  await holes.getByRole('checkbox').check();
  await group(page, 'Room to keep free').getByLabel('This part').selectOption('known');
  await group(page, 'Zone 1').getByLabel('Reach').fill('20');
  await group(page, 'Room to keep free').getByRole('checkbox').check();
  await button(page, 'Save').click();

  await expect(entry(page, 'Outrunner 28')).toContainText('Yours');
  await expect(entry(page, 'Outrunner 28')).toContainText('measured');
  await expect(library(page)).toContainText('Every size is measured on the real part.');
  await expect(library(page).getByRole('region', { name: 'Room to keep free' })).toHaveText(/For cables\s*20 mm at the far end/);

  // Only the user's own can be deleted, and it asks first.
  await button(page, 'Delete').click();
  await question(page, /Delete Outrunner 28 from the library\?/).getByRole('button', { name: 'Delete' }).click();
  await expect(entry(page, 'Outrunner 28')).toHaveCount(0);
  await expect(button(page, 'Delete')).toHaveCount(0);
  await expect(button(page, 'Edit')).toBeFocused();
  expect(errors).toEqual([]);
});

test('Escape closes the library while it still deletes a component', async ({ page }) => {
  const { errors } = await open(page);
  await openLibrary(page);
  await button(page, 'Copy').click();
  await library(page).getByLabel('Model').fill('Kit motor');
  await button(page, 'Save').click();
  await expect(title(page)).toHaveText('Hobbywing Kit motor');
  const deleted = await page.evaluateHandle(() => window.__acwMockCore!.hold('components_remove'));
  await button(page, 'Delete').click();
  await question(page, /Delete Hobbywing Kit motor/).getByRole('button', { name: 'Delete' }).click();
  await page.keyboard.press('Escape');
  await expect(library(page)).toHaveCount(0);
  // Opened again before the core has answered, it still takes no other change.
  await openLibrary(page);
  await expect(title(page)).toHaveText('Hobbywing Kit motor');
  for (const name of ['Edit', 'Delete', 'New component']) await expect(button(page, name)).toBeDisabled();
  await deleted.evaluate((go) => go());
  await expect(entry(page, 'Kit motor')).toHaveCount(0);
  await expect(title(page)).toContainText('3652SL');
  await expect(button(page, 'Edit')).toBeEnabled();
  expect(errors).toEqual([]);
});

test('a component picked while another one is deleted stays picked', async ({ page }) => {
  const { errors } = await open(page);
  await openLibrary(page);
  await button(page, 'Copy').click();
  await library(page).getByLabel('Model').fill('Kit motor');
  await button(page, 'Save').click();
  await expect(title(page)).toHaveText('Hobbywing Kit motor');
  const deleted = await page.evaluateHandle(() => window.__acwMockCore!.hold('components_remove'));
  await button(page, 'Delete').click();
  await question(page, /Delete Hobbywing Kit motor/).getByRole('button', { name: 'Delete' }).click();
  await entry(page, 'HS-422').getByRole('button').click();
  await expect(title(page)).toHaveText('Hitec HS-422');
  await deleted.evaluate((go) => go());
  await expect(entry(page, 'Kit motor')).toHaveCount(0);
  await expect(title(page)).toHaveText('Hitec HS-422');
  await expect(entry(page, 'HS-422').getByRole('button')).toBeFocused();
  expect(errors).toEqual([]);
});

test('a delete that fails names its component when another one shows', async ({ page }) => {
  const { errors } = await open(page);
  await openLibrary(page);
  await button(page, 'Copy').click();
  await library(page).getByLabel('Model').fill('Kit motor');
  await button(page, 'Save').click();
  await expect(title(page)).toHaveText('Hobbywing Kit motor');
  const deleted = await page.evaluateHandle(() => window.__acwMockCore!.hold('components_remove'));
  await button(page, 'Delete').click();
  await question(page, /Delete Hobbywing Kit motor/).getByRole('button', { name: 'Delete' }).click();
  await entry(page, 'HS-422').getByRole('button').click();
  await page.evaluate(() => window.__acwMockCore?.closeLibrary({ code: 'io', detail: 'the disk is full' }));
  await deleted.evaluate((go) => go());
  await expect(title(page)).toHaveText('Hitec HS-422');
  await expect(library(page).getByRole('alert').filter({ hasText: /^Hobbywing Kit motor: / })).toHaveCount(1);
  expect(errors).toEqual([]);
});

test('a copy is another product: unsaved until Save, and without sources', async ({ page }) => {
  const { errors } = await open(page);
  await openLibrary(page);
  await entry(page, 'RS-540SH').getByRole('button').click();
  await button(page, 'Copy').click();
  await expect(library(page).getByLabel('Model')).toHaveValue('RS-540SH (copy)');
  await expect(library(page).getByText('Source:')).toHaveCount(0);
  expect(await sent(page)).toEqual([]);
  await library(page).getByLabel('Model').fill('Kit motor');
  // What the core refuses shows, and the form keeps what was typed.
  await group(page, 'Body').getByLabel('Length').fill('0');
  await button(page, 'Save').click();
  await expect(library(page).getByRole('alert')).toContainText('A value breaks a rule for components.');
  await group(page, 'Body').getByLabel('Length').fill('57');
  // Enter in a field saves, as the button does.
  await group(page, 'Body').getByLabel('Length').press('Enter');
  await expect(entry(page, 'Kit motor')).toContainText('Yours');
  await expect(title(page)).toHaveText('Mabuchi Motor Kit motor');
  await expect(library(page).getByRole('alert')).toHaveCount(0);

  // A new name shows everywhere, and an empty one keeps the heading until then.
  await button(page, 'Edit').click();
  await library(page).getByLabel('Maker').fill('');
  await library(page).getByLabel('Model').fill('');
  await expect(title(page)).toHaveText('Mabuchi Motor Kit motor');
  await library(page).getByLabel('Model').fill('Spare motor');
  // While the library saves, nothing more can be typed and nothing leaves the form.
  const saved = await page.evaluateHandle(() => window.__acwMockCore!.hold('components_save'));
  await button(page, 'Save').click();
  await expect(library(page).getByLabel('Model')).toBeDisabled();
  await page.keyboard.press('Escape');
  await expect(library(page).getByLabel('Model')).toHaveValue('Spare motor');
  await saved.evaluate((go) => go());
  await expect(title(page)).toHaveText('Spare motor');
  await expect(entry(page, 'Spare motor').getByRole('button')).toHaveAttribute('title', /Spare motor/);
  expect(errors).toEqual([]);
});

test('what was typed is dropped only when the user says so', async ({ page }) => {
  const { errors } = await open(page);
  await openLibrary(page);
  const ask = question(page, /Leave without saving\?/);
  // A form nobody typed in closes at once, and Escape goes back one step at a time.
  await button(page, 'Edit').click();
  await page.keyboard.press('Escape');
  await expect(button(page, 'Edit')).toBeFocused();
  await button(page, 'Edit').click();
  await library(page).getByLabel('Model').fill('Another one');
  await page.keyboard.press('Escape');
  await expect(ask.getByRole('button', { name: 'Keep editing' })).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(ask).toHaveCount(0);
  await expect(library(page).getByLabel('Model')).toHaveValue('Another one');
  await expect(library(page).getByLabel('Model')).toBeFocused();
  // Every other way out asks too: the list, a new component and the close button.
  for (const leave of [entry(page, 'HS-422').getByRole('button'), button(page, 'New component'), button(page, 'Cancel'), button(page, 'Close the component library')]) {
    await leave.click();
    await ask.getByRole('button', { name: 'Keep editing' }).click();
    await expect(library(page).getByLabel('Model')).toHaveValue('Another one');
  }
  // A click beside the library counts as one as well.
  await page.mouse.click(5, 450);
  await expect(ask).toBeVisible();
  await ask.getByRole('button', { name: 'Keep editing' }).click();
  // Whoever goes on typing is back in the field they were in.
  const weight = group(page, 'Weight').getByLabel('Weight', { exact: true });
  await weight.fill('230');
  await page.keyboard.press('Escape');
  await page.keyboard.press('Enter');
  await expect(weight).toBeFocused();
  await entry(page, 'HS-422').getByRole('button').click();
  await ask.getByRole('button', { name: 'Discard' }).click();
  await expect(title(page)).toHaveText('Hitec HS-422');
  await expect(button(page, 'Save')).toHaveCount(0);
  await expect(entry(page, 'HS-422').getByRole('button')).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(library(page)).toHaveCount(0);
  expect(await sent(page)).toEqual([]);
  expect(errors).toEqual([]);
});

test('without the library the built-in components show and nothing can be changed', async ({ page }) => {
  const { errors } = await open(page);
  await page.evaluate(() => window.__acwMockCore?.closeLibrary({ code: 'io', detail: 'the disk is full' }));
  await openLibrary(page);
  await expect(library(page).getByRole('alert')).toContainText('the disk is full');
  await expect(entry(page, 'HS-422')).toBeVisible();
  for (const name of ['New component', 'Edit', 'Copy']) await expect(button(page, name)).toBeDisabled();
  expect(errors).toEqual([]);
});

test('it is no longer among the settings, and opens without a project', async ({ page }) => {
  const { errors } = await open(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const settings = page.getByRole('dialog', { name: 'Settings' });
  await expect(settings.getByRole('button', { name: 'Component library' })).toHaveCount(0);
  await page.keyboard.press('Escape');
  await openLibrary(page);
  await expect(button(page, 'Add to a part…')).toBeDisabled();
  await expect(button(page, 'Add to a part…')).toHaveAttribute('title', /part/);
  expect(errors).toEqual([]);
});
