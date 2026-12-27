import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// A new component from its maker's STEP file and datasheet (F-403, NF-12,
// F-709; docs/architecture.md, "A component from its files"). The core's
// half has its tests in crates/acw-app/tests/component_files.rs; here the
// form shows where each value stands, leaves the user what the files do not
// settle, and saves nothing before Save.

const library = (page: Page) => page.getByRole('dialog', { name: 'Component library' });
const group = (page: Page, name: string) => library(page).getByRole('group', { name, exact: true });
const button = (page: Page, name: string) => library(page).getByRole('button', { name, exact: true });
const card = (page: Page) => library(page).getByRole('region', { name: "From the maker's files" });
const holes = (page: Page) => group(page, 'Mounting holes');
const waits = (page: Page) => library(page).locator('footer').getByRole('status');

async function newComponent(page: Page) {
  const app = await open(page);
  await page.getByRole('banner').getByRole('button', { name: 'Component library' }).click();
  await button(page, 'New component').click();
  await expect(card(page)).toBeVisible();
  return app;
}

const sent = (page: Page, command: string) =>
  page.evaluate((name) => window.__acwMockCore?.calls.filter((c) => c.command === name).map((c) => c.args), command);

test('a motor is filled in from its files, and the user decides what they leave open', async ({ page }) => {
  const { errors, outside } = await newComponent(page);
  await expect(library(page).getByRole('alert')).toHaveCount(0);
  await button(page, 'Choose files…').click();

  // The STEP file is measured at once. Its 2.5 mm hole could be for two screws.
  await expect(card(page).getByRole('group', { name: 'motor.step' })).toBeVisible();
  await expect(group(page, 'Body').getByRole('textbox', { name: 'Diameter' })).toHaveValue('28');
  await expect(group(page, 'Body')).toContainText('3D model');
  await expect(group(page, 'Body')).not.toContainText('Entered by hand');
  await expect(holes(page).getByRole('textbox', { name: 'Hole to opposite hole' })).toHaveValue('16');
  await expect(holes(page).getByRole('combobox', { name: 'Screw' })).toHaveValue('');
  await expect(holes(page)).toContainText('The hole is 2.5 mm wide. Which screw is it for?');
  await expect(waits(page)).toHaveText('A marked field waits for you to decide.');

  // No page goes to a model before the user says so, and the card says where it goes.
  expect(await sent(page, 'component_datasheet_read')).toEqual([]);
  await expect(card(page)).toContainText('Its pages go to Anthropic');
  await button(page, 'Read the datasheet').click();
  await expect(card(page)).toContainText('Mock model found 17 values.');
  await expect(library(page).locator('#component-title')).toHaveText('Musterwerk MW-2830');
  // The datasheet says which screw. Each value says where it stands.
  await expect(holes(page).getByRole('combobox', { name: 'Screw' })).toHaveValue('M3');
  await expect(holes(page)).toContainText('3D model, page 2');
  await expect(group(page, 'Weight')).toContainText('Page 1: “78 g”');
  await expect(card(page).getByRole('list', { name: 'The datasheet also says' })).toContainText('Body, Width: 41 mm');

  // Two things are left: a value from a picture, and one the files differ in.
  await expect(waits(page)).toHaveText('2 marked fields wait for you to decide.');
  await expect(button(page, 'Save')).toBeDisabled();
  const length = group(page, 'Shaft').getByRole('textbox', { name: 'Length', exact: true });
  await expect(length).toHaveValue('');
  await button(page, 'Show').click();
  await expect(group(page, 'Shaft').getByRole('button', { name: '14 mm' })).toBeFocused();
  await expect(group(page, 'Shaft').getByRole('group', { name: 'Values for Length' })).toContainText('Page 2: “Shaft Ø4 x 12.5 mm”');
  await expect(group(page, 'Shaft')).not.toContainText('Entered by hand');
  await group(page, 'Shaft').getByRole('button', { name: '12.5 mm' }).click();
  await expect(length).toHaveValue('12.5');
  // The focus goes on to the next one.
  const current = group(page, 'Electrical data').getByRole('group', { name: 'Values for Steady current' });
  await expect(current).toContainText('Read from a picture. Compare it with the page, then click it.');
  await expect(current.getByRole('button', { name: '32 A' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(waits(page)).toHaveCount(0);
  await expect(button(page, 'Save')).toBeFocused();

  // Nothing is in the library yet.
  expect(await sent(page, 'components_save')).toEqual([]);
  await expect(library(page).getByRole('list', { name: 'Brushless motors' }).getByRole('listitem')).toHaveCount(1);
  const url = library(page).getByLabel('Web address of its files');
  await url.fill('example.com/mw-2830');
  await expect(library(page).getByRole('alert')).toHaveText('The web address of the files needs to start with https://.');
  await expect(button(page, 'Save')).toBeDisabled();
  await url.fill('https://example.com/mw-2830');
  await button(page, 'Save').click();

  const sources = library(page).getByRole('region', { name: 'Where the values come from' });
  await expect(sources).toContainText("The maker's 3D model (STEP)");
  await expect(sources).toContainText("The maker's datasheet, page 3");
  await expect(sources).toContainText('https://example.com/mw-2830');
  // Nobody held the motor yet, so its sizes stay marked.
  await expect(library(page).getByRole('note')).toContainText('Still to measure on your own part: body, boss round the shaft, shaft, and mounting holes.');
  const [saved] = (await sent(page, 'components_save')) as { draft: Record<string, unknown>; files_url: string }[];
  expect(saved!.files_url).toBe('https://example.com/mw-2830');
  expect(saved!.draft).toMatchObject({
    maker: 'Musterwerk',
    model: 'MW-2830',
    shaft: { length_mm: 12.5 },
    mount: { holes: [{ thread: 'M3', pitch_circle_mm: 16, count: 4, first_deg: 45, depth_mm: 5 }] },
    electrical: { current_a: 32 },
  });
  // The closed form forgets the files.
  await expect.poll(() => sent(page, 'component_files_open')).toEqual([{ open: true }, { open: false }]);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('what the user typed stays, and the side of the file is theirs to pick', async ({ page }) => {
  const { errors } = await newComponent(page);
  await library(page).getByRole('textbox', { name: 'Model' }).fill('My motor');
  await button(page, 'Choose files…').click();
  await expect(group(page, 'Body').getByRole('textbox', { name: 'Diameter' })).toHaveValue('28');
  await group(page, 'Body').getByRole('textbox', { name: 'Diameter' }).fill('28.4');
  await expect(group(page, 'Body')).toContainText('Entered by hand, with no source');
  await button(page, 'Read the datasheet').click();
  await expect(library(page).getByRole('textbox', { name: 'Maker' })).toHaveValue('Musterwerk');
  await expect(library(page).getByRole('textbox', { name: 'Model' })).toHaveValue('My motor');
  await expect(group(page, 'Body').getByRole('textbox', { name: 'Diameter' })).toHaveValue('28.4');

  // Mounted by its back, the motor has other holes, and its shaft is at the far end.
  await card(page).getByLabel('Side that sits on the mount, as drawn below').selectOption({ label: '2: 2 holes' });
  await expect(group(page, 'Shaft').getByLabel('Comes out')).toHaveValue('away');
  await expect(group(page, 'Boss round the shaft').getByLabel('This part')).toHaveValue('none');
  await expect(card(page)).toContainText('1 hole on this side is in no circle or rectangle and is left out.');
  await expect(holes(page).getByRole('group', { name: 'Values for Hole to opposite hole' })).toContainText('The files give more than one value.');
  await holes(page).getByRole('textbox', { name: 'Hole to opposite hole' }).fill('19');
  await expect(holes(page).getByRole('group', { name: 'Values for Hole to opposite hole' })).toHaveCount(0);

  // A file that is taken out takes its values along. What was typed in its
  // row of holes stays, beside the row the datasheet has.
  const circles = holes(page).getByRole('textbox', { name: 'Hole to opposite hole' });
  await button(page, 'Take motor.step out').click();
  await expect(circles).toHaveCount(2);
  await expect(circles.nth(0)).toHaveValue('16');
  await expect(circles.nth(1)).toHaveValue('19');
  await button(page, 'Take motor.pdf out').click();
  await expect(circles).toHaveCount(1);
  await expect(circles).toHaveValue('19');
  await expect(library(page).getByRole('textbox', { name: 'Maker' })).toHaveValue('');
  await expect(library(page).getByRole('textbox', { name: 'Model' })).toHaveValue('My motor');
  await expect(group(page, 'Body').getByRole('textbox', { name: 'Length', exact: true })).toHaveValue('');
  await expect(group(page, 'Shaft').getByLabel('This part')).toHaveValue('none');

  // What is typed is not dropped without a question.
  await page.keyboard.press('Escape');
  await expect(library(page).getByRole('group', { name: /Leave without saving/ })).toBeVisible();
  expect(errors).toEqual([]);
});

test('files are dropped on the open form alone, and one it cannot take says why', async ({ page }) => {
  const { errors } = await newComponent(page);
  await page.evaluate(() => window.__acwMockCore!.drag('over'));
  await expect(card(page)).toContainText('Drop the files to read them.');
  await page.evaluate(() => window.__acwMockCore!.drag('away'));
  await expect(card(page)).toContainText('The app takes the values from them and keeps no copy.');

  // A name is text, whatever it holds (F-810).
  const name = '<img src=x onerror=alert(1)>.zip';
  await page.evaluate((file) => window.__acwMockCore!.componentFiles({ name: file, error: { code: 'component_file_kind', detail: 'x' } }), name);
  await page.evaluate(() => window.__acwMockCore!.drag('drop'));
  await expect(card(page).getByRole('alert')).toHaveText(`${name}: This is no STEP file and no PDF.`);
  await expect(library(page).locator('img')).toHaveCount(0);

  await page.evaluate(() => window.__acwMockCore!.componentFiles(['step_file']));
  await page.evaluate(() => window.__acwMockCore!.drag('drop'));
  await expect(card(page).getByRole('group', { name: 'motor.step' })).toBeVisible();
  await expect(card(page).getByRole('alert')).toHaveCount(0);
  await expect(button(page, 'Read the datasheet')).toHaveCount(0);
  await holes(page).getByRole('button', { name: 'M3', exact: true }).click();
  await expect(library(page).getByRole('alert')).toHaveText('A component needs a model name.');

  // A copy and a component that is there have no files.
  await button(page, 'Cancel').click();
  await button(page, 'Discard').click();
  await button(page, 'Edit').click();
  await expect(library(page).getByRole('textbox', { name: 'Maker' })).toBeVisible();
  await expect(card(page)).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('the reading can be stopped, and says why it ended early', async ({ page }) => {
  const { errors } = await newComponent(page);
  await page.evaluate(() => window.__acwMockCore!.componentFiles(['datasheet'], 'waits'));
  await button(page, 'Choose files…').click();
  await button(page, 'Read the datasheet').click();
  await expect(card(page).getByRole('status')).toHaveText('Mock model is reading. Values so far: 0');
  await button(page, 'Stop').click();
  await expect(card(page).getByRole('status')).toHaveText('Stopped. Values found: 0');

  await button(page, 'Read it again').click();
  await page.evaluate(() => window.__acwMockCore!.endDatasheet({ limit: 'cost', allowed: 0.5, used: 0.51 }));
  await expect(card(page)).toContainText('this request reached its limit of 0.50 US dollars');
  await button(page, 'Read it again').click();
  await page.evaluate(() => window.__acwMockCore!.endDatasheet({ code: 'model_unreachable', detail: 'connection refused' }));
  await expect(card(page).getByRole('alert')).toContainText('The model could not be reached.');
  await button(page, 'Read it again').click();
  await page.evaluate(() => window.__acwMockCore!.endDatasheet('read'));
  await expect(card(page)).toContainText('Mock model found 17 values.');
  // Without a STEP file nothing says the body's shape: the form says so too.
  await expect(group(page, 'Shaft')).toContainText('In neither file. Most parts like this have it so.');

  // A second reading that fails takes nothing away.
  const screw = holes(page).getByRole('combobox', { name: 'Screw' });
  await screw.selectOption('M4');
  await button(page, 'Read it again').click();
  await expect(card(page).getByRole('status')).toHaveText('Mock model is reading. Values so far: 0');
  await expect(library(page).getByRole('textbox', { name: 'Maker' })).toHaveValue('Musterwerk');
  await page.evaluate(() => window.__acwMockCore!.endDatasheet({ code: 'model_unreachable', detail: 'connection refused' }));
  await expect(card(page).getByRole('alert')).toContainText('The model could not be reached.');
  await expect(library(page).getByRole('textbox', { name: 'Maker' })).toHaveValue('Musterwerk');
  await expect(screw).toHaveValue('M4');
  expect(errors).toEqual([]);
});

test('another new form starts without the files of the one before', async ({ page }) => {
  const { errors } = await newComponent(page);
  await button(page, 'Choose files…').click();
  await expect(group(page, 'Body').getByRole('textbox', { name: 'Diameter' })).toHaveValue('28');
  await button(page, 'New component').click();
  await button(page, 'Discard').click();
  await expect(card(page).getByRole('group', { name: 'motor.step' })).toHaveCount(0);
  await expect(group(page, 'Body').getByRole('textbox', { name: 'Diameter' })).toHaveValue('');
  expect(await sent(page, 'component_files_open')).toEqual([{ open: true }, { open: false }, { open: true }]);
  expect(errors).toEqual([]);
});
