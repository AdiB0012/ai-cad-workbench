import { expect, test, type Page } from '@playwright/test';
import { MOCK_PHOTO } from '../src/lib/core/mock-print-failures';
import { called, open, steps } from './app';

// A print that went wrong (F-907): what the user says of it, with a photo,
// the changes the app tried, the causes outside the design, and the question
// to the assistant. The mocked core knows a few of the changes;
// crates/acw-app/tests/print_failures.rs has the search on the real kernel.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const prints = (page: Page) => panel(page).getByRole('region', { name: 'Prints' });
const records = (page: Page, part: string) => prints(page).getByRole('list', { name: `Prints of ${called(part)}, newest first` }).locator('li[data-print]');
const form = (page: Page) => prints(page).getByRole('group', { name: 'Record a print of Motor mount' });
const card = (page: Page) => page.getByRole('region', { name: 'Changes after a failed print' });
const changes = (page: Page) => card(page).getByRole('list', { name: 'Fixes' }).getByRole('listitem');

async function openProject(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(prints(page)).toContainText('No print of Motor mount is recorded yet.');
  return opened;
}

/** Records a failed print of the motor mount, whose cause is `cause`. */
async function failed(page: Page, cause: string) {
  await prints(page).getByRole('button', { name: 'Mark as printed…' }).click();
  await form(page).getByRole('radio', { name: 'Failed' }).check();
  await form(page).getByRole('radio', { name: cause }).check();
  await form(page).getByRole('button', { name: 'Record' }).click();
}

const sent = (page: Page, command: string) =>
  page.evaluate((name) => window.__acwMockCore?.calls.filter((c) => c.command === name).map((c) => c.args) ?? [], command);

test('a failed print leads to a change of the part, and the next print names it (F-907)', async ({ page }) => {
  const { errors, outside } = await openProject(page);
  await prints(page).getByRole('button', { name: 'Mark as printed…' }).click();
  // Only a print that failed is asked what went wrong.
  await expect(form(page).getByRole('group', { name: 'What went wrong?' })).toHaveCount(0);
  await form(page).getByRole('radio', { name: 'Failed' }).check();
  await expect(form(page).getByRole('group', { name: 'What went wrong?' }).getByRole('radio')).toHaveCount(7);
  await expect(form(page).getByRole('button', { name: 'Add a photo…' })).toHaveCount(0);
  await form(page).getByRole('radio', { name: 'Broke along a layer' }).check();

  // A photo that cannot be read says why, and a cancelled dialog changes nothing.
  await page.evaluate(() => window.__acwMockCore?.pickPhoto({ code: 'photo_kind', detail: 'image/heic' }));
  await form(page).getByRole('button', { name: 'Add a photo…' }).click();
  await expect(form(page).getByRole('alert')).toContainText('Save a photo of another kind, such as HEIC, as JPEG first.');
  await page.evaluate((photo) => window.__acwMockCore?.pickPhoto(photo), MOCK_PHOTO);
  await form(page).getByRole('button', { name: 'Add a photo…' }).click();
  await expect(form(page).getByRole('img', { name: 'Photo of the failed print' })).toBeVisible();
  await expect(form(page).getByRole('alert')).toHaveCount(0);
  await form(page).getByRole('textbox', { name: /Note/ }).fill('Snapped at the foot');
  await form(page).getByRole('button', { name: 'Record' }).click();

  expect(await sent(page, 'edit_call')).toEqual([
    {
      tool: 'record_print',
      input: { part: 'motor_mount', result: 'failed', failure: { cause: 'broke_along_layer', photo: MOCK_PHOTO.file }, note: 'Snapped at the foot' },
      label: 'Record a failed print of Motor mount',
      based_on: expect.any(Number),
    },
  ]);

  // The card says what was printed, what to change and why, and what else it can be.
  await expect(card(page)).toBeFocused();
  await expect(card(page).getByRole('heading', { level: 3 })).toHaveText('Motor mount: Broke along a layer');
  await expect(card(page)).toContainText('Snapped at the foot');
  await expect(card(page).getByRole('img', { name: 'Photo of the failed print' })).toBeVisible();
  await expect(card(page)).toContainText("the app goes by the part's shape: most of the load along X, its longest side, and less along the others.");
  const petg = changes(page).filter({ hasText: 'Print it in PETG instead of PLA' });
  await expect(petg).toContainText('Its layers hold 35 MPa, those of PLA 31 MPa.');
  await expect(petg).toHaveAttribute('title', /^Source: /);
  await expect(card(page).getByRole('status')).toContainText('Each change was tried alone');
  await expect(card(page).getByRole('list', { name: 'Or it is not the part' }).getByRole('listitem')).toHaveText([
    'Slicer The nozzle is too cold, or prints too fast for its heat.',
    'Slicer The fan cools too much.',
    'Printer The nozzle is partly clogged.',
  ]);

  // Nothing is changed or in the preview before the user says so, and applying a change is one undo step.
  await expect(card(page).getByText('In the preview')).toHaveCount(0);
  await petg.getByRole('button').click();
  await expect(petg).toContainText('In the preview');
  // The card is longer than its room, and what decides on the preview is in sight.
  await expect(card(page).getByRole('button', { name: 'Apply fix' })).toBeInViewport({ ratio: 1 });
  await expect(card(page).getByRole('heading', { level: 3 })).toBeInViewport({ ratio: 1 });
  await card(page).getByRole('button', { name: 'Apply fix' }).click();
  await expect(card(page)).toHaveCount(0);
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(steps(page).first()).toContainText('Print it in PETG instead of PLA');

  const record = records(page, 'motor_mount').first();
  await expect(record).toContainText('Broke along a layer');
  await expect(record.getByRole('img', { name: 'Photo of the failed print' })).toBeVisible();
  await prints(page).getByRole('button', { name: 'Mark as printed…' }).click();
  await form(page).getByRole('button', { name: 'Record' }).click();
  await expect(records(page, 'motor_mount')).toHaveCount(2);
  await expect(records(page, 'motor_mount').first()).toContainText(/Next try after the failed print of .* \(Broke along a layer\)/);
  // The later print answers the failed one, so nothing more is asked about it.
  await expect(records(page, 'motor_mount').nth(1).getByRole('button')).toHaveCount(0);
  expect(outside).toEqual([]);
  expect(errors).toEqual([]);
});

test('strings are not the design’s fault, and a part that does not fit counts as printed (F-907)', async ({ page }) => {
  const { errors } = await openProject(page);
  await failed(page, 'Strings');
  await expect(card(page).getByRole('status')).toHaveText('The design is not the cause. No change of the part helps against this.');
  await expect(changes(page)).toHaveCount(0);
  await expect(card(page).getByRole('list', { name: 'Look here instead' }).getByRole('listitem').first()).toHaveText('Filament The filament is damp. Dry the spool.');
  await card(page).getByRole('button', { name: 'Leave it as it is' }).last().click();
  await expect(card(page)).toHaveCount(0);

  // The record can say something else later, and its form has what it says now.
  const record = records(page, 'motor_mount').first();
  await record.getByRole('button', { name: 'Change what went wrong…' }).click();
  const again = prints(page).getByRole('group', { name: 'What went wrong with a print of Motor mount' });
  await expect(again.getByRole('radio', { name: 'Strings' })).toBeChecked();
  await expect(again.getByRole('radio', { name: 'Strings' })).toBeFocused();
  await again.getByRole('radio', { name: 'Does not fit' }).check();
  await expect(again).toContainText('Next, say how each hole and joint fits.');
  await again.getByRole('button', { name: 'Save' }).click();
  await expect(again).toHaveCount(0);
  await expect(record).toHaveAttribute('data-result', 'ok');
  await expect(record).toContainText('Did it fit?');
  await expect(card(page)).toHaveCount(0);
  expect((await sent(page, 'edit_call')).at(-1)).toMatchObject({ tool: 'report_failure', input: { record: 1, cause: 'does_not_fit' } });

  // A print that came out can break later.
  await record.getByRole('button', { name: 'Something is wrong with it…' }).click();
  await again.getByRole('radio', { name: 'Broke elsewhere' }).check();
  await again.getByRole('button', { name: 'Save' }).click();
  await expect(record).toHaveAttribute('data-result', 'failed');
  await expect(card(page)).toContainText('Motor mount: Broke elsewhere');
  expect(errors).toEqual([]);
});

test('the photo goes to the assistant only with the click that says so (F-907, D-11)', async ({ page }) => {
  const { errors } = await openProject(page);
  await page.evaluate((photo) => window.__acwMockCore?.pickPhoto(photo), MOCK_PHOTO);
  await prints(page).getByRole('button', { name: 'Mark as printed…' }).click();
  await form(page).getByRole('radio', { name: 'Failed' }).check();
  await form(page).getByRole('radio', { name: 'Came off the plate' }).check();
  await form(page).getByRole('button', { name: 'Add a photo…' }).click();
  await form(page).getByRole('button', { name: 'Record' }).click();
  await expect(card(page)).toContainText('With “Ask with the photo”, the photo goes to Anthropic.');
  await card(page).getByRole('button', { name: 'Ask the assistant' }).click();

  const chat = page.getByRole('complementary', { name: 'Assistant', exact: true });
  await expect(chat).toContainText('My print of Motor mount came off the plate. What should I change?');
  await expect(chat.getByRole('list', { name: 'Images' })).toHaveCount(0);
  // What the app told the model is there to read.
  await chat.getByText('What the app told the assistant').click();
  await expect(chat).toContainText('[From the app, not typed by the user] Print 1 of part `motor_mount` went wrong');
  await expect(chat).toContainText('I looked at what the app tried.');

  await records(page, 'motor_mount').first().getByRole('button', { name: 'What can I change?' }).click();
  await card(page).getByRole('button', { name: 'Ask with the photo' }).click();
  await expect(chat.getByRole('list', { name: 'Images' }).getByRole('listitem')).toHaveText(['print.jpg']);
  expect((await sent(page, 'chat_ask_print')).map((args) => (args as { photo: boolean }).photo)).toEqual([false, true]);
  expect(errors).toEqual([]);
});

test('the note can go, and undo closes the form of a print that is gone (F-907)', async ({ page }) => {
  const { errors } = await openProject(page);
  await prints(page).getByRole('button', { name: 'Mark as printed…' }).click();
  await form(page).getByRole('radio', { name: 'Failed' }).check();
  await form(page).getByRole('radio', { name: 'Strings' }).check();
  await form(page).getByRole('textbox', { name: /Note/ }).fill('Like a spider web');
  await form(page).getByRole('button', { name: 'Record' }).click();
  await card(page).getByRole('button', { name: 'Leave it as it is' }).last().click();
  const record = records(page, 'motor_mount').first();
  await expect(record).toContainText('Like a spider web');

  const again = prints(page).getByRole('group', { name: 'What went wrong with a print of Motor mount' });
  await record.getByRole('button', { name: 'Change what went wrong…' }).click();
  await expect(again.getByRole('textbox', { name: /Note/ })).toHaveValue('Like a spider web');
  await again.getByRole('textbox', { name: /Note/ }).fill('');
  await again.getByRole('button', { name: 'Save' }).click();
  await expect(again).toHaveCount(0);
  await expect(record).toContainText('Strings');
  await expect(record).not.toContainText('Like a spider web');
  await card(page).getByRole('button', { name: 'Leave it as it is' }).last().click();

  // Both steps back with the form open: the print is gone, and another one can be recorded.
  await record.getByRole('button', { name: 'Change what went wrong…' }).click();
  await expect(again).toBeVisible();
  const undo = page.getByRole('button', { name: 'Undo', exact: true });
  await undo.click();
  await undo.click();
  await expect(records(page, 'motor_mount')).toHaveCount(0);
  await expect(again).toHaveCount(0);
  await expect(prints(page).getByRole('button', { name: 'Mark as printed…' })).toBeVisible();
  expect(errors).toEqual([]);
});

test('a program from outside in the conversation gets neither the question nor the photo (F-907, F-310)', async ({ page }) => {
  const { errors } = await openProject(page);
  await page.evaluate((photo) => window.__acwMockCore?.pickPhoto(photo), MOCK_PHOTO);
  await prints(page).getByRole('button', { name: 'Mark as printed…' }).click();
  await form(page).getByRole('radio', { name: 'Failed' }).check();
  await form(page).getByRole('radio', { name: 'Came off the plate' }).check();
  await form(page).getByRole('button', { name: 'Add a photo…' }).click();
  await form(page).getByRole('button', { name: 'Record' }).click();
  await expect(card(page).getByRole('button', { name: 'Ask with the photo' })).toBeEnabled();

  // Its plan waits for the user, whose next words go to it.
  await page.evaluate(async () => {
    const core = window.__acwMockCore;
    await core?.invoke('clients_set_on', { on: true });
    core?.connectProgram('Claude Code');
    const input = { summary: 'A thicker base plate', steps: ['Make it 5 mm thick'], assertions: [{ id: 'ok', kind: 'checks_pass', part: 'motor_mount' }] };
    core?.scriptReply({ pieces: [], calls: [{ id: 'mcp-plan', tool: 'submit_plan', input, state: 'ok', code: null, detail: null }] });
    core?.programBegins('Claude Code', 'Make the base thicker');
  });
  await expect(page.getByRole('complementary', { name: 'Assistant', exact: true })).toContainText('A thicker base plate');
  await expect(card(page)).toContainText('Another program works in the conversation, and what you say there goes to it.');
  await expect(card(page).getByRole('button', { name: 'Ask the assistant' })).toBeDisabled();
  await expect(card(page).getByRole('button', { name: 'Ask with the photo' })).toHaveCount(0);
  await expect(card(page)).not.toContainText('Anthropic');
  expect(await sent(page, 'chat_ask_print')).toEqual([]);
  expect(errors).toEqual([]);
});
