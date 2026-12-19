import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// The assistant panel (F-200, F-309): the conversation the core keeps, the
// reply as it streams, images and the selection on a message. The mocked
// core's model repeats the message unless a test scripts its reply.

const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const box = (page: Page) => assistant(page).getByRole('textbox', { name: 'Message to the assistant' });
const conversation = (page: Page) => assistant(page).getByRole('list', { name: 'Conversation' });
const messages = (page: Page) => conversation(page).locator(':scope > li.message');

async function openGearbox(page: Page) {
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await page
    .getByRole('complementary', { name: 'Project', exact: true })
    .getByRole('button', { name: 'Open project…' })
    .click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
}

test('a message gets a reply that streams in and stays in the conversation', async ({ page }) => {
  const { errors, outside } = await open(page);
  await expect(conversation(page)).toContainText('Open a project to talk about it');
  await expect(box(page)).toBeDisabled();
  await openGearbox(page);
  await expect(assistant(page).getByTestId('model-menu')).toHaveText('Mock model');

  await page.evaluate(() =>
    window.__acwMockCore?.scriptReply({ pieces: ['The base ', 'is 4 mm ', 'thick.'] }),
  );
  await box(page).fill('How thick is the base?');
  await expect(assistant(page).getByRole('button', { name: 'Send' })).toBeEnabled();
  await box(page).press('Enter');
  await expect(box(page)).toHaveValue('');
  await expect(messages(page)).toHaveCount(2);
  await expect(messages(page).nth(0)).toContainText('How thick is the base?');
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'streaming');
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'done');
  await expect(messages(page).nth(1)).toHaveText(/Assistant:\s*The base is 4 mm thick\./);

  // Shift+Enter starts a new line; the second message carries both.
  await box(page).fill('Why');
  await box(page).press('Shift+Enter');
  await box(page).pressSequentially('so thin?');
  await expect(box(page)).toHaveValue('Why\nso thin?');
  await assistant(page).getByRole('button', { name: 'Send' }).click();
  await expect(messages(page)).toHaveCount(4);
  await expect(messages(page).nth(3)).toContainText('You said: Why\nso thin?');
  const sent = await page.evaluate(() =>
    window.__acwMockCore?.calls.filter((c) => c.command === 'chat_send').map((c) => c.args),
  );
  expect(sent).toEqual([{ text: 'How thick is the base?' }, { text: 'Why\nso thin?' }]);
  // Model output shows as text, never as HTML (F-810). The reply before it
  // must finish first: Enter does nothing while a reply streams.
  await expect(messages(page).nth(3)).toHaveAttribute('data-state', 'done');
  await page.evaluate(() => window.__acwMockCore?.scriptReply({ pieces: ['<b>bold</b>'] }));
  await box(page).fill('Markup?');
  await box(page).press('Enter');
  await expect(messages(page).nth(5)).toHaveAttribute('data-state', 'done');
  await expect(messages(page).nth(5)).toContainText('<b>bold</b>');
  await expect(messages(page).nth(5).locator('b')).toHaveCount(0);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a reply shows the tools it called, and the turn goes on with their results', async ({ page }) => {
  const { errors, outside } = await open(page);
  await openGearbox(page);
  await page.evaluate(() => {
    const core = window.__acwMockCore;
    core?.scriptReply({
      pieces: ['Let me look.'],
      calls: [
        { id: 'call-1', tool: 'get_model_summary', input: { detail: 'outline' }, state: 'ok', code: null, detail: null },
        {
          id: 'call-2',
          tool: 'set_parameter',
          input: { name: 'base_t', value: '5 mm' },
          state: 'failed',
          code: 'DENIED',
          detail: 'set_parameter@1 is not a read tool; the clarify phase offers only read tools',
        },
      ],
    });
    core?.scriptReply({ pieces: ['The base is 4 mm thick.'] });
  });
  await box(page).fill('How thick is the base?');
  await box(page).press('Enter');
  await expect(messages(page)).toHaveCount(3);
  const first = messages(page).nth(1);
  const calls = first.getByRole('list', { name: 'Tools the assistant used' }).getByRole('listitem');
  await expect(calls).toHaveCount(2);
  await expect(calls.nth(0)).toHaveText(/get_model_summary\s*done/);
  await expect(calls.nth(1)).toHaveAttribute('data-state', 'failed');
  await expect(calls.nth(1)).toContainText('set_parameter');
  await expect(calls.nth(1)).toContainText('failed');
  await expect(calls.nth(1)).toContainText('the clarify phase offers only read tools');
  await expect(messages(page).nth(2)).toHaveAttribute('data-state', 'done');
  await expect(messages(page).nth(2)).toContainText('The base is 4 mm thick.');
  await expect(assistant(page).getByRole('button', { name: 'Send' })).toBeVisible();
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the selection and the attached images go with the message', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await page.getByRole('button', { name: 'motor_mount', exact: true }).click();
  const composer = assistant(page);
  await expect(composer).toContainText('With the selection: motor_mount (the whole part)');

  await page.evaluate(() =>
    window.__acwMockCore?.pickImage({ name: 'sketch.png', media_type: 'image/png', bytes: 245760 }),
  );
  await composer.getByRole('button', { name: 'Attach' }).click();
  await expect(composer).toContainText('sketch.png, 240 KB');
  // A file that is no image is refused, with the reason.
  await page.evaluate(() => window.__acwMockCore?.pickImage({ name: 'notes.txt', media_type: null, bytes: 12 }));
  await composer.getByRole('button', { name: 'Attach' }).click();
  await expect(page.getByRole('alert')).toContainText('The file is not a PNG, JPEG, GIF or WebP image.');
  // A second image, then one taken off again.
  await page.evaluate(() =>
    window.__acwMockCore?.pickImage({ name: 'photo.jpg', media_type: 'image/jpeg', bytes: 2 * 1024 * 1024 }),
  );
  await composer.getByRole('button', { name: 'Attach' }).click();
  await expect(composer).toContainText('photo.jpg, 2.0 MB');
  await composer.getByRole('button', { name: 'Remove photo.jpg' }).click();
  await expect(composer).not.toContainText('photo.jpg');

  // An image alone is a message too; the box may stay empty.
  await composer.getByRole('button', { name: 'Send' }).click();
  await expect(messages(page)).toHaveCount(2);
  const sent = messages(page).nth(0);
  await expect(sent.getByRole('list', { name: 'With the selection' })).toHaveText('motor_mount (the whole part)');
  await expect(sent.getByRole('list', { name: 'Images' })).toHaveText('sketch.png');
  // The images went with the message; the selection stays for the next.
  await expect(composer).not.toContainText('sketch.png, 240 KB');
  await expect(composer).toContainText('With the selection: motor_mount');
  // Clearing the selection sends the next message without it.
  await composer.getByRole('button', { name: 'Clear the selection' }).click();
  await expect(composer).not.toContainText('With the selection');
});

test('a reply can be stopped, keeps what it said, and a failed one says why (F-309)', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await page.evaluate(() => window.__acwMockCore?.scriptReply({ pieces: ['Let me think'], end: 'hang' }));
  await box(page).fill('Design a gearbox.');
  await box(page).press('Enter');
  await expect(messages(page).nth(1)).toContainText('Let me think');
  // While it answers, Send gives way to Stop, and a second message waits.
  await expect(assistant(page).getByRole('button', { name: 'Send' })).toHaveCount(0);
  await box(page).fill('Hello?');
  await box(page).press('Enter');
  await expect(box(page)).toHaveValue('Hello?');
  await assistant(page).getByRole('button', { name: 'Stop' }).click();
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'stopped');
  await expect(messages(page).nth(1)).toContainText('Let me think');
  await expect(messages(page).nth(1)).toContainText('Stopped.');
  await expect(assistant(page).getByRole('button', { name: 'Send' })).toBeEnabled();

  await page.evaluate(() =>
    window.__acwMockCore?.scriptReply({
      pieces: [],
      end: { fail: { code: 'model_refused', detail: 'the model refused the request (429): rate limited' } },
    }),
  );
  await box(page).press('Enter');
  await expect(messages(page).nth(3)).toHaveAttribute('data-state', 'failed');
  await expect(messages(page).nth(3)).toContainText('The model refused the request.');
  await expect(messages(page).nth(3)).toContainText('(429): rate limited');
});

test('without a model the box waits for one, and a new project starts a new conversation', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await box(page).fill('Hi');
  await box(page).press('Enter');
  await expect(messages(page)).toHaveCount(2);
  await page.evaluate(() => window.__acwMockCore?.connectModel(null));
  await expect(assistant(page).getByTestId('model-menu')).toHaveText('Choose a model');
  await expect(box(page)).toBeDisabled();
  await expect(assistant(page).getByRole('button', { name: 'Attach' })).toBeDisabled();
  await page.evaluate(() => window.__acwMockCore?.connectModel('Mock model'));
  await page.keyboard.press('Control+K');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('Write to the assistant');
  await page.keyboard.press('Enter');
  await expect(box(page)).toBeFocused();

  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/crashed'));
  await box(page).blur();
  await page.keyboard.press('Control+O');
  await expect(page.getByRole('dialog', { name: 'Restore unsaved edits?' })).toBeVisible();
  await expect(messages(page)).toHaveCount(0);
});
