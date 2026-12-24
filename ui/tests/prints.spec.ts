import { expect, test, type Page } from '@playwright/test';
import { called, open } from './app';

// Print records (F-903, AD-14): the Prints section of the part in view,
// "Mark as printed…" as one undo step, and a record that turns outdated
// once the part changes. The mocked core keeps the records as the core
// does; crates/acw-tools/tests/record_print.rs runs the tool itself.

const PLA = 'Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate';

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const prints = (page: Page) => panel(page).getByRole('region', { name: 'Prints' });
const records = (page: Page, part: string) =>
  prints(page).getByRole('list', { name: `Prints of ${called(part)}, newest first` }).locator('li[data-print]');
const form = (page: Page, part: string) => prints(page).getByRole('group', { name: `Record a print of ${called(part)}` });
const steps = (page: Page) => page.getByRole('list', { name: 'Steps, newest first' }).getByRole('listitem');

async function openProject(page: Page, name = 'gearbox') {
  const opened = await open(page);
  await page.evaluate((n) => window.__acwMockCore?.pickFolder(`/projects/${n}`), name);
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText(name);
  return opened;
}

const sent = (page: Page) =>
  page.evaluate(() => window.__acwMockCore?.calls.filter((c) => c.command === 'edit_call').map((c) => c.args) ?? []);

test('a print is recorded as one undo step, and an edit makes it outdated (F-903)', async ({ page }) => {
  const { errors, outside } = await openProject(page);
  // The first part is open until another one comes into view.
  await expect(prints(page)).toContainText('No print of Motor mount is recorded yet.');
  await panel(page).getByRole('button', { name: 'Spur gear', exact: true }).click();
  await expect(prints(page)).toContainText('No print of Spur gear is recorded yet.');
  await panel(page).getByRole('button', { name: 'Motor mount', exact: true }).click();
  await expect(prints(page)).toContainText('No print of Motor mount is recorded yet.');

  await prints(page).getByRole('button', { name: 'Mark as printed…' }).click();
  const printed = form(page, 'motor_mount').getByRole('radio', { name: 'Printed' });
  await expect(printed).toBeChecked();
  await expect(printed).toBeFocused();
  await form(page, 'motor_mount').getByRole('textbox', { name: /Note/ }).fill('Slight stringing between the screw bosses');
  await form(page, 'motor_mount').getByRole('button', { name: 'Record' }).click();
  await expect(form(page, 'motor_mount')).toHaveCount(0);

  await expect(records(page, 'motor_mount')).toHaveCount(1);
  const record = records(page, 'motor_mount').first();
  await expect(record).toContainText('Printed');
  await expect(record).toContainText(new RegExp(`Version [0-9a-f]{8} · ${PLA}`));
  await expect(record).toContainText('Slight stringing between the screw bosses');
  await expect(record).not.toContainText('Outdated');
  expect(await sent(page)).toEqual([
    {
      tool: 'record_print',
      input: { part: 'motor_mount', result: 'ok', note: 'Slight stringing between the screw bosses' },
      label: 'Mark Motor mount as printed',
      based_on: expect.any(Number),
    },
  ]);
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(steps(page).first()).toHaveText('Mark Motor mount as printed');

  // A thicker plate is another version: the record stays, outdated (AD-14).
  const expression = panel(page).getByRole('group', { name: 'base_t' }).getByRole('textbox', { name: 'Expression of base_t' });
  await expression.fill('5 mm');
  await expression.press('Enter');
  await expect(record).toContainText('Outdated');
  await expect(record.getByText('Outdated')).toHaveAttribute('title', 'The part has changed since this print.');

  // Undo brings the printed version back, and undo again takes the record away.
  const undo = page.getByRole('button', { name: 'Undo' });
  await undo.click();
  await expect(record).not.toContainText('Outdated');
  await undo.click();
  await expect(prints(page)).toContainText('No print of Motor mount is recorded yet.');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the palette marks a part, a failed print is kept, and the form closes with Escape', async ({ page }) => {
  const { errors } = await openProject(page);
  await page.keyboard.press('Control+K');
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  await palette.getByRole('combobox').fill('Mark spur_gear as printed');
  await page.keyboard.press('Enter');
  // The palette selects the part, so the section shows it, with its form open.
  await expect(page.getByRole('region', { name: 'Selection' }).getByRole('listitem')).toHaveText(['Spur gear (the whole part)']);
  await form(page, 'spur_gear').getByRole('radio', { name: 'Failed' }).check();
  await form(page, 'spur_gear').getByRole('button', { name: 'Record' }).click();
  await expect(records(page, 'spur_gear')).toHaveCount(1);
  await expect(records(page, 'spur_gear').first()).toHaveAttribute('data-result', 'failed');
  await expect(records(page, 'spur_gear').first()).toContainText('Failed');

  // Another part in view closes the form: its note never reaches that part.
  await prints(page).getByRole('button', { name: 'Mark as printed…' }).click();
  await form(page, 'spur_gear').getByRole('textbox', { name: /Note/ }).fill('Not for the mount');
  await expect(form(page, 'spur_gear')).toContainText('This records the part as it is now');
  await panel(page).getByRole('button', { name: 'Motor mount', exact: true }).click();
  await expect(prints(page).getByRole('group')).toHaveCount(0);
  await panel(page).getByRole('button', { name: 'Spur gear', exact: true }).click();
  await expect(form(page, 'spur_gear')).toHaveCount(0);
  await prints(page).getByRole('button', { name: 'Mark as printed…' }).click();
  await expect(form(page, 'spur_gear').getByRole('textbox', { name: /Note/ })).toHaveValue('');
  await expect(form(page, 'spur_gear').getByRole('radio', { name: 'Printed' })).toBeChecked();
  await form(page, 'spur_gear').getByRole('button', { name: 'Cancel' }).click();

  // A second record comes first; Escape and Cancel close the form unsent.
  await prints(page).getByRole('button', { name: 'Mark as printed…' }).click();
  await page.keyboard.press('Escape');
  await expect(form(page, 'spur_gear')).toHaveCount(0);
  await prints(page).getByRole('button', { name: 'Mark as printed…' }).click();
  await form(page, 'spur_gear').getByRole('button', { name: 'Cancel' }).click();
  await expect(form(page, 'spur_gear')).toHaveCount(0);
  await prints(page).getByRole('button', { name: 'Mark as printed…' }).click();
  await form(page, 'spur_gear').getByRole('button', { name: 'Record' }).click();
  await expect(records(page, 'spur_gear')).toHaveCount(2);
  await expect(records(page, 'spur_gear').first()).toHaveAttribute('data-print', '2');
  await expect(records(page, 'spur_gear').first()).toHaveAttribute('data-result', 'ok');
  expect(errors).toEqual([]);
});

test('a part made for no printer is refused, and the form says why', async ({ page }) => {
  const { errors } = await openProject(page, 'no-target');
  await panel(page).getByRole('button', { name: 'Motor mount', exact: true }).click();
  await prints(page).getByRole('button', { name: 'Mark as printed…' }).click();
  await form(page, 'motor_mount').getByRole('button', { name: 'Record' }).click();
  await expect(form(page, 'motor_mount').getByRole('status')).toContainText(
    'the part is made for no printer and material yet; set a target first (F-800)',
  );
  await expect(prints(page)).toContainText('No print of Motor mount is recorded yet.');
  expect(errors).toEqual([]);
});
