import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// Settings > Component library (F-400, F-402): the built-in motors, servos
// and batteries say what nobody has measured yet; the user confirms or
// corrects a size, enters a component by hand, copies one, restores a
// built-in one and deletes their own.

const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings' });
const form = (page: Page) => settings(page).getByRole('group', { name: /./ }).first();
const group = (page: Page, name: string) => settings(page).getByRole('group', { name, exact: true });
const pick = (page: Page, name: string) => settings(page).getByRole('listitem').filter({ hasText: name });
const button = (page: Page, name: string) => settings(page).getByRole('button', { name, exact: true });

async function components(page: Page) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await settings(page).getByRole('navigation').getByRole('button', { name: 'Component library' }).click();
  await expect(settings(page).getByRole('heading', { level: 3 })).toHaveText('Component library');
}

const sent = (page: Page) =>
  page.evaluate(() => window.__acwMockCore?.calls.filter((c) => c.command.startsWith('components_')).map((c) => c.args));

test('the built-in components show their sizes, sources and what nobody measured', async ({ page }) => {
  const { errors, outside } = await open(page);
  await components(page);
  await expect(settings(page).getByRole('list', { name: 'Brushless motors' }).getByRole('button')).toHaveText([
    'Hobbywing QuicRun 3652SL G2 4000KV',
  ]);
  await expect(settings(page).getByRole('list', { name: 'Batteries' }).getByRole('button')).toHaveCount(2);
  await expect(pick(page, 'HS-422')).toContainText('not measured');

  await expect(form(page).getByRole('note')).toHaveText(
    'Not measured on the real part: body, shaft, and mounting holes. Size not known yet: boss round the shaft.',
  );
  await expect(group(page, 'Body').getByLabel('Diameter')).toHaveValue('36');
  await expect(group(page, 'Body')).toContainText('Source: User Manual, QuicRun 3652/3660 G2');
  await expect(group(page, 'Shaft').getByLabel('Across the flat')).toHaveValue('2.8');
  const holes = group(page, 'Mounting holes');
  await expect(holes.getByLabel('Screw', { exact: true })).toHaveValue('M3');
  await expect(holes.getByLabel('Hole to opposite hole')).toHaveValue('25.4');
  await expect(holes.getByLabel('How many')).toHaveValue('6');
  await expect(holes.getByLabel('Deepest a screw may go')).toHaveValue('5.5');
  await expect(settings(page).getByRole('img', { name: 'From above' }).locator('.hole')).toHaveCount(6);
  await expect(button(page, 'Save')).toBeDisabled();
  await expect(button(page, 'Restore')).toHaveCount(0);

  await pick(page, 'WP 1060').getByRole('button').click();
  await expect(group(page, 'Body').getByLabel('Width')).toHaveValue('32');
  await expect(group(page, 'Mounting holes').getByLabel('This part')).toHaveValue('none');
  expect(errors).toEqual([]);
  // A source is text: nothing loads from it.
  expect(outside).toEqual([]);
});

test('a size the user measured is confirmed, and Restore takes it back', async ({ page }) => {
  const { errors } = await open(page);
  await components(page);
  // The boss gets the size the manual leaves out; the holes are as published.
  await group(page, 'Boss round the shaft').getByLabel('This part').selectOption('known');
  await expect(settings(page).getByRole('alert')).toHaveText('The marked fields need a number.');
  await expect(button(page, 'Save')).toBeDisabled();
  // The other groups keep their sources and the drawing stays meanwhile.
  await expect(group(page, 'Body')).toContainText('Source: User Manual');
  await expect(settings(page).getByRole('img', { name: 'From the side' })).toBeVisible();
  await group(page, 'Mounting holes').getByLabel('How many').fill('2.5');
  await group(page, 'Boss round the shaft').getByLabel('Diameter').fill('11,1');
  await group(page, 'Boss round the shaft').getByLabel('Height').fill('2');
  await expect(settings(page).getByRole('alert')).toHaveText('The number of holes needs to be a whole number.');
  await group(page, 'Mounting holes').getByLabel('How many').fill('6');
  await group(page, 'Boss round the shaft').getByRole('checkbox').check();
  await group(page, 'Mounting holes').getByRole('checkbox').check();
  // A changed size loses its source before it is saved.
  await group(page, 'Body').getByLabel('Length').fill('53');
  await expect(group(page, 'Body')).toContainText('Entered by hand, with no source');
  await button(page, 'Save').click();

  await expect(form(page).getByRole('note')).toHaveText('Not measured on the real part: body and shaft.');
  await expect(pick(page, '3652SL')).toContainText('Edited');
  await expect(group(page, 'Mounting holes')).toContainText('Source: User Manual');
  await expect(group(page, 'Body')).not.toContainText('Source:');
  await expect(button(page, 'Save')).toBeDisabled();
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
  const ask = settings(page).getByRole('group', { name: /Remove your edit of Hobbywing QuicRun/ });
  await ask.getByRole('button', { name: 'Cancel' }).click();
  await expect(ask).toHaveCount(0);
  await button(page, 'Restore').click();
  await ask.getByRole('button', { name: 'Restore' }).click();
  await expect(group(page, 'Body').getByLabel('Length')).toHaveValue('52');
  await expect(pick(page, '3652SL')).not.toContainText('Edited');
  expect(errors).toEqual([]);
});

test('a component entered by hand joins the list', async ({ page }) => {
  const { errors } = await open(page);
  await components(page);
  await button(page, 'New component').click();
  await expect(form(page).getByRole('heading', { level: 4 })).toHaveText('New component');
  await expect(settings(page).getByRole('alert')).toHaveCount(0);
  await settings(page).getByLabel('Model').fill('Outrunner 28');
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
  await expect(settings(page).getByRole('img', { name: 'From above' }).locator('.hole')).toHaveCount(4);
  await holes.getByRole('checkbox').check();
  await group(page, 'Room to keep free').getByLabel('This part').selectOption('known');
  await group(page, 'Zone 1').getByLabel('Reach').fill('20');
  await group(page, 'Room to keep free').getByRole('checkbox').check();
  await button(page, 'Save').click();

  await expect(pick(page, 'Outrunner 28')).toContainText('Yours');
  await expect(pick(page, 'Outrunner 28')).not.toContainText('not measured');
  await expect(form(page)).toContainText('Every size is measured on the real part.');

  // Only the user's own can be deleted, and it asks first.
  await button(page, 'Delete').click();
  const ask = settings(page).getByRole('group', { name: /Delete Outrunner 28 from the library\?/ });
  await ask.getByRole('button', { name: 'Delete' }).click();
  await expect(pick(page, 'Outrunner 28')).toHaveCount(0);
  await expect(button(page, 'Delete')).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('a copy is another product: unsaved until Save, and without sources', async ({ page }) => {
  const { errors } = await open(page);
  await components(page);
  await pick(page, 'RS-540SH').getByRole('button').click();
  await button(page, 'Copy').click();
  await expect(settings(page).getByLabel('Model')).toHaveValue('RS-540SH (copy)');
  await expect(settings(page).getByText('Source:')).toHaveCount(0);
  expect(await sent(page)).toEqual([]);
  await settings(page).getByLabel('Model').fill('Kit motor');
  // What the core refuses shows, and the form keeps what was typed.
  await group(page, 'Body').getByLabel('Length').fill('0');
  await button(page, 'Save').click();
  await expect(settings(page).getByRole('alert')).toContainText('A value breaks a rule for components.');
  await group(page, 'Body').getByLabel('Length').fill('57');
  await button(page, 'Save').click();
  await expect(pick(page, 'Kit motor')).toContainText('Yours');
  await expect(settings(page).getByRole('alert')).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('without the library the built-in components show and nothing can be changed', async ({ page }) => {
  const { errors } = await open(page);
  await page.evaluate(() => window.__acwMockCore?.closeLibrary({ code: 'io', detail: 'the disk is full' }));
  await components(page);
  await expect(settings(page).getByRole('alert')).toContainText('the disk is full');
  await expect(pick(page, 'HS-422')).toBeVisible();
  await expect(group(page, 'Body').getByLabel('Length')).toBeDisabled();
  await expect(button(page, 'New component')).toBeDisabled();
  await expect(button(page, 'Copy')).toBeDisabled();
  expect(errors).toEqual([]);
});
