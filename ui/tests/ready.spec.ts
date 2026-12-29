import { expect, test, type Locator, type Page } from '@playwright/test';
import type { CommandName } from '../src/lib/core/types';
import { makeEmpty, open, steps } from './app';

// The ready-made parts to start from (ACW-150; docs/architecture.md,
// "Ready-made parts"): the gallery, the short form with its ghost, and the
// one call it sends. No model is connected. The mocked core answers the
// forms with what the core itself answers for them;
// crates/acw-app/tests/ready_parts.rs builds the parts with the real kernel.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const gallery = (page: Page) => page.getByRole('dialog', { name: 'Ready-made parts' });
const card = (page: Page, name: string) => gallery(page).getByRole('button', { name: new RegExp(`^${name}`) });
const form = (page: Page, name: string) => page.getByRole('dialog', { name, exact: true });
const field = (page: Page, name: string) => page.getByRole('textbox', { name, exact: true });
const slider = (page: Page, name: string) => page.getByRole('slider', { name, exact: true });
const add = (page: Page) => page.getByRole('button', { name: 'Add', exact: true });
const legend = (page: Page) => page.getByText('Preview, not added yet');
const row = (page: Page, id: string) => panel(page).locator(`li[data-part="${id}"]`);

/** What the tooltip of every length says, where nothing stands below it. */
const PLAIN = 'A number, or an expression such as wall_t / 2';
const READY_PARTS = [
  'motor_mount',
  'servo_mount',
  'bearing_block',
  'wheel',
  'tyre',
  'wishbone',
  'front_upright',
  'rear_upright',
  'rocker',
  'differential_housing',
  'battery_tray',
  'electronics_box',
  'body_post',
];

async function openProject(page: Page, name: string, button = 'Open project…') {
  const opened = await open(page);
  // No model has to help.
  await page.evaluate((folder) => {
    window.__acwMockCore?.connectModel(null);
    window.__acwMockCore?.pickFolder(folder);
  }, `/projects/${name}`);
  await panel(page).getByRole('button', { name: button }).click();
  if (button === 'New project…') await makeEmpty(page);
  await expect(panel(page).getByRole('button', { name: 'Ready-made parts' })).toBeEnabled();
  return opened;
}

const sent = (page: Page, command: CommandName) =>
  page.evaluate((c) => window.__acwMockCore?.calls.filter((call) => call.command === c).map((call) => call.args) ?? [], command);

/** The tool and the input of each hand edit so far. */
const edits = async (page: Page) =>
  ((await sent(page, 'edit_call')) as { tool: string; input: Record<string, unknown> }[]).map(({ tool, input }) => ({ tool, input }));

/** Whether nothing in `box` is cut off at its side. */
const whole = (box: Locator) =>
  box.evaluate((root) => [...root.querySelectorAll('label, p, span, h2, button')].filter((e) => e.clientWidth > 0 && e.scrollWidth > e.clientWidth + 1).map((e) => e.textContent));

for (const colorScheme of ['light', 'dark'] as const) {
  test.describe(`in the ${colorScheme} theme`, () => {
    test.use({ colorScheme });

    test('the gallery shows every ready-made part with its picture', async ({ page }, info) => {
      const { errors, outside } = await openProject(page, 'workshop');
      await panel(page).getByRole('button', { name: 'Ready-made parts' }).click();
      const cards = gallery(page).getByRole('listitem');
      await expect(cards).toHaveCount(READY_PARTS.length);
      for (const picture of await cards.locator('img').all()) {
        await expect.poll(() => picture.evaluate((img: HTMLImageElement) => img.complete && img.naturalWidth)).toBeGreaterThan(100);
      }
      expect(await whole(gallery(page))).toEqual([]);
      await info.attach(`gallery-${colorScheme}`, { body: await page.screenshot(), contentType: 'image/png' });
      expect([errors, outside]).toEqual([[], []]);
    });
  });
}

test('a servo mount is made without a model, as one step (AC-23, F-105)', async ({ page }) => {
  const { errors } = await openProject(page, 'by-hand', 'New project…');
  await panel(page).getByRole('button', { name: 'Start from a ready-made part' }).click();
  await card(page, 'Servo mount').click();
  await expect(gallery(page)).toBeHidden();

  // The name is there to be typed over, and the servo comes from the library.
  await expect(field(page, 'Name')).toBeFocused();
  await expect(field(page, 'Name')).toHaveValue('Servo mount');
  await expect(page.getByRole('combobox', { name: 'Servo', exact: true })).toHaveText(/Hitec HS-422/);
  await expect(legend(page)).toBeVisible();
  // The library does not know where the servo's holes are.
  await expect(field(page, 'Holes along')).toHaveAccessibleDescription('Measure yours.');
  await expect(field(page, 'Air below')).toHaveAccessibleDescription(PLAIN);

  await page.keyboard.type('Steering servo');
  await field(page, 'Holes along').fill('49,5');
  await page.getByRole('combobox', { name: 'Foot screws' }).selectOption('M4');
  await expect(field(page, 'Holes along')).toHaveAccessibleDescription(PLAIN);
  await expect(add(page)).toBeEnabled();
  expect(await edits(page)).toEqual([]);
  await add(page).click();

  await expect(form(page, 'Servo mount')).toBeHidden();
  await expect(legend(page)).toBeHidden();
  await expect(row(page, 'steering_servo')).toContainText('Steering servo');
  expect(await edits(page)).toEqual([
    {
      tool: 'add_ready_part',
      input: { ready_part: 'servo_mount', part: 'steering_servo', values: { holes_x: 49.5, screw: 'M4' }, language: 'en' },
    },
  ]);
  // It is a part like any other: its sizes are parameters, and one undo takes all of it back.
  await expect(panel(page).getByRole('group', { name: 'steering_servo_wall', exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'History', exact: true }).or(page.getByRole('tab', { name: 'History', exact: true })).click();
  await expect(steps(page).first()).toHaveText('Add part Steering servo');
  await page.getByRole('button', { name: /^Undo/ }).click();
  await expect(panel(page)).toContainText('No parts yet.');
  expect(errors).toEqual([]);
});

test('a housing for a differential asks for what nobody publishes, and has two halves (ACW-243)', async ({ page }) => {
  const { errors } = await openProject(page, 'by-hand', 'New project…');
  await panel(page).getByRole('button', { name: 'Start from a ready-made part' }).click();
  await card(page, 'Differential housing').click();
  const housing = form(page, 'Differential housing');
  await expect(housing).toContainText('It makes two parts. One of them is the lid.');
  // The library knows neither the outputs of this differential nor the pinion that drives it.
  await expect(page.getByRole('combobox', { name: 'Output bearings' })).toHaveAccessibleDescription('Measure yours.');
  for (const name of ['Between the bearings', 'Bevel pinion diameter', 'Axle to pinion back']) {
    await expect(field(page, name)).toHaveAccessibleDescription('Measure yours.');
  }
  await expect(field(page, 'Middle to hinge')).toHaveAccessibleDescription(PLAIN);
  await page.getByRole('combobox', { name: 'Output bearings' }).selectOption('6800');
  await field(page, 'Bevel pinion diameter').fill('13,5');
  await expect(page.getByRole('combobox', { name: 'Output bearings' })).toHaveAccessibleDescription('');
  await add(page).click();
  await expect(housing).toBeHidden();
  await expect(row(page, 'differential_housing')).toBeVisible();
  await expect(row(page, 'differential_housing_lid')).toBeVisible();
  expect((await edits(page)).map(({ input }) => input.values)).toEqual([{ bearing: '6800', pinion_d: 13.5 }]);
  expect(errors).toEqual([]);
});

test('a length outside its bounds says so at its field, and the ghost stays', async ({ page }) => {
  await openProject(page, 'workshop');
  await panel(page).getByRole('button', { name: 'Ready-made parts' }).click();
  await card(page, 'Bearing block').click();
  await expect(legend(page)).toBeVisible();
  const height = field(page, 'Axle height');
  await height.fill('200');
  await expect(height).toHaveAccessibleDescription('It can be 11 to 80 mm.');
  await expect(height).toHaveAttribute('aria-invalid', 'true');
  await expect(legend(page)).toBeVisible();

  // Enter tries it, and nothing is made.
  await height.press('Enter');
  await expect(height).toHaveAccessibleDescription('It can be 11 to 80 mm.');
  await expect(row(page, 'bearing_block')).toHaveCount(0);

  // An expression with a parameter of the project is a length too.
  await height.fill('base_t * 6');
  await expect(height).toHaveAccessibleDescription(PLAIN);
  await expect(slider(page, 'Axle height')).toHaveValue('24');
  // An empty field takes back what the form starts with.
  await height.fill('');
  await height.press('Tab');
  await expect(height).toHaveValue('20');
  await expect(slider(page, 'Axle height')).toHaveValue('20');
});

test('the slider moves the ghost, and only Add changes the model', async ({ page }) => {
  await openProject(page, 'workshop');
  await panel(page).getByRole('button', { name: 'Ready-made parts' }).click();
  await card(page, 'Body post').click();
  await expect(legend(page)).toBeVisible();
  const height = slider(page, 'Height');
  await expect(height).toHaveAttribute('aria-valuetext', '50 mm');
  await height.focus();
  for (let i = 0; i < 5; i += 1) await page.keyboard.press('ArrowRight');
  await expect(field(page, 'Height')).toHaveValue('55');
  const asked = async () => ((await sent(page, 'edit_calls_preview')) as { calls: { input: { values: unknown } }[] }[]).at(-1)?.calls[0]?.input.values;
  await expect.poll(asked).toEqual({ height: 55 });
  expect(await edits(page)).toEqual([]);

  await page.keyboard.press('Escape');
  await expect(form(page, 'Body post')).toBeHidden();
  await expect(legend(page)).toBeHidden();
  expect(await edits(page)).toEqual([]);
});

test('a tyre takes its sizes from the wheel of the project', async ({ page }) => {
  await openProject(page, 'workshop');
  const start = async (name: string) => {
    await panel(page).getByRole('button', { name: 'Ready-made parts' }).click();
    await card(page, name).click();
    await expect(legend(page)).toBeVisible();
  };
  await start('Wheel');
  await field(page, 'Name').fill('Front wheel');
  await add(page).click();
  await expect(row(page, 'front_wheel')).toBeVisible();

  await start('Tyre');
  await expect(page.getByRole('combobox', { name: 'Wheel', exact: true })).toHaveText(/Front wheel/);
  await expect(field(page, 'Rim diameter')).toHaveValue('56');
  await expect(field(page, 'Rim diameter')).toHaveAccessibleDescription('From Front wheel');
  await add(page).click();
  await expect(row(page, 'tyre')).toBeVisible();
  expect((await edits(page)).at(-1)?.input).toEqual({ ready_part: 'tyre', part: 'tyre', values: {}, language: 'en' });

  // The next one gets a name of its own.
  await start('Tyre');
  await expect(field(page, 'Name')).toHaveValue('Tyre 2');
  await field(page, 'Name').fill('tyre');
  await expect(field(page, 'Name')).toHaveAttribute('aria-invalid', 'true');
  await expect(add(page)).toBeDisabled();
});

test('the palette opens one at once, and the keyboard alone is enough (NF-20)', async ({ page }) => {
  await openProject(page, 'workshop');
  await page.keyboard.press('ControlOrMeta+k');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('ready-made part: bat');
  await page.keyboard.press('Enter');
  await expect(form(page, 'Battery tray')).toBeVisible();
  await expect(field(page, 'Name')).toBeFocused();
  await expect(legend(page)).toBeVisible();
  await page.keyboard.press('Enter');
  await expect(row(page, 'battery_tray')).toBeVisible();

  // Escape closes the gallery, and the focus goes back to its button.
  const opener = panel(page).getByRole('button', { name: 'Ready-made parts' });
  await opener.focus();
  await page.keyboard.press('Enter');
  await expect(gallery(page)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(gallery(page)).toBeHidden();
  await expect(opener).toBeFocused();
});

test('the library opens at the servo, and the form is still there after it', async ({ page }) => {
  await openProject(page, 'workshop');
  await panel(page).getByRole('button', { name: 'Ready-made parts' }).click();
  await card(page, 'Servo mount').click();
  await field(page, 'Thickness').fill('5');
  await form(page, 'Servo mount').getByRole('button', { name: 'Component library…' }).click();
  const library = page.getByRole('dialog', { name: 'Component library' });
  await expect(library.getByRole('heading', { name: 'Hitec HS-422' })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(library).toBeHidden();
  await expect(field(page, 'Thickness')).toHaveValue('5');
  await expect(canvas(page)).toBeVisible();
});

test('a wheel that got too wide for a tyre is not offered, and a form that cannot be filled in says why', async ({ page }) => {
  await openProject(page, 'workshop');
  const start = async (name: string) => {
    await panel(page).getByRole('button', { name: 'Ready-made parts' }).click();
    await card(page, name).click();
  };
  await start('Wheel');
  // A long name makes a short id, so its parameters have room behind it.
  await field(page, 'Name').fill('Wheel for the front axle of the car that drives in the rain');
  await add(page).click();
  const id = 'wheel_for_the_front_axle_of_the_car_that';
  await expect(row(page, id)).toBeVisible();
  const width = panel(page).getByRole('textbox', { name: `Expression of ${id}_width` });
  await width.fill('62 mm');
  await width.press('Enter');
  await expect(panel(page).getByRole('group', { name: `${id}_width` })).toContainText('62.00 mm');
  await start('Tyre');
  await expect(page.getByRole('combobox', { name: 'Wheel', exact: true }).getByRole('option')).toHaveText(['None']);
  await page.keyboard.press('Escape');

  // Whatever the core refuses before there is a field to show it at.
  await page.evaluate(() =>
    window.__acwMockCore?.refuseForms({
      field: 'values.width',
      message: 'it takes 16 mm to 60 mm, not 62 mm',
      why: { kind: 'out_of_range', least: '16', most: '60' },
    }),
  );
  await start('Tyre');
  await expect(form(page, 'Tyre').getByRole('status')).toHaveText('Refused: Width. It can be 16 to 60 mm.');
  await expect(add(page)).toBeDisabled();
});

test('everything fits in German', async ({ page }) => {
  await openProject(page, 'workshop');
  await page.keyboard.press('ControlOrMeta+k');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('Deutsch');
  await page.keyboard.press('Enter');
  await expect(page.locator('html')).toHaveAttribute('lang', 'de');
  for (const id of READY_PARTS) {
    await page.locator('[data-action="part.ready"]').click();
    const box = page.getByRole('dialog', { name: 'Fertige Teile' });
    expect(await whole(box)).toEqual([]);
    await box.locator(`[data-action="ready.${id}"]`).click();
    await expect(page.getByText('Vorschau, noch nicht hinzugefügt')).toBeVisible();
    const panel = page.locator('[role="dialog"]').filter({ has: page.locator('#ready-name') });
    expect(await whole(panel), id).toEqual([]);
    await page.keyboard.press('Escape');
    await expect(panel).toHaveCount(0);
  }
});
