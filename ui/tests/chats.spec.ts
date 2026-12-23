import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// D-11: the project's conversations, in the menu of the assistant panel's
// head: a new one, and the earlier ones to read again and go on with.

const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const box = (page: Page) => assistant(page).getByRole('textbox', { name: 'Message to the assistant' });
const messages = (page: Page) => assistant(page).getByRole('list', { name: 'Conversation' }).locator(':scope > li.message');
const trigger = (page: Page) => assistant(page).getByTestId('chat-menu');
const menu = (page: Page) => page.getByRole('menu', { name: 'Conversations' });
const earlier = (page: Page) => menu(page).getByRole('menuitemradio');
const fresh = (page: Page) => menu(page).getByRole('menuitem', { name: 'New conversation' });

async function openProject(page: Page) {
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await page
    .getByRole('complementary', { name: 'Project', exact: true })
    .getByRole('button', { name: 'Open project…' })
    .click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
}

/** Goes from the open project to another, as from the palette. */
async function change(page: Page, name: string) {
  await page.evaluate((folder) => window.__acwMockCore!.invoke('project_open', { folder }), `/projects/${name}`);
  await expect(page.getByRole('banner')).toContainText(name);
}

async function ask(page: Page, text: string) {
  const before = await messages(page).count();
  await box(page).fill(text);
  await box(page).press('Enter');
  await expect(messages(page)).toHaveCount(before + 2);
  await expect(messages(page).last()).toHaveAttribute('data-state', 'done');
}

const calls = (page: Page, command: string) =>
  page.evaluate((name) => window.__acwMockCore?.calls.filter((c) => c.command === name).length, command);

test('a new conversation starts empty, and an earlier one opens again and goes on', async ({ page }) => {
  const { errors, outside } = await open(page);
  // Without a project there is no conversation to keep.
  await expect(trigger(page)).toHaveCount(0);
  await openProject(page);

  // Nothing yet: the menu has the new conversation only, and that is this one.
  await trigger(page).click();
  await expect(trigger(page)).toHaveAttribute('aria-expanded', 'true');
  // The button's tooltip would cover the menu's first item.
  await expect(trigger(page)).not.toHaveAttribute('title');
  await expect(fresh(page)).toBeDisabled();
  await expect(earlier(page)).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(menu(page)).toHaveCount(0);
  await expect(trigger(page)).toBeFocused();
  await expect(trigger(page)).toHaveAttribute('title', /Start a new conversation/);

  await ask(page, 'How thick is the base?');
  await trigger(page).click();
  await expect(earlier(page)).toHaveCount(1);
  await expect(earlier(page).first()).toHaveAttribute('aria-checked', 'true');
  await fresh(page).click();
  // The panel is empty, and the next key goes into the message box.
  await expect(menu(page)).toHaveCount(0);
  await expect(messages(page)).toHaveCount(0);
  await expect(box(page)).toBeFocused();

  // The first request may hold markup: the list shows it as text (F-810).
  await ask(page, 'Why is <b>that hole</b> 4.4 mm?');
  await trigger(page).click();
  await expect(earlier(page)).toHaveCount(2);
  await expect(earlier(page).nth(0)).toContainText('Why is <b>that hole</b> 4.4 mm?');
  await expect(earlier(page).nth(0)).toHaveAttribute('aria-checked', 'true');
  await expect(earlier(page).nth(1)).toContainText('How thick is the base?');
  await expect(earlier(page).nth(1)).toContainText(/\d{1,2}:\d{2}/);
  await expect(menu(page).locator('b')).toHaveCount(0);

  await earlier(page).nth(1).click();
  await expect(messages(page)).toHaveCount(2);
  await expect(messages(page).first()).toContainText('How thick is the base?');
  await expect(box(page)).toBeFocused();
  // Going on with it moves it to the top.
  await ask(page, 'And the lid?');
  await expect(messages(page)).toHaveCount(4);
  await trigger(page).click();
  await expect(earlier(page).nth(0)).toContainText('How thick is the base?');
  await expect(earlier(page).nth(0)).toHaveAttribute('aria-checked', 'true');
  // A pick of the one shown changes nothing, and closes the menu.
  await earlier(page).nth(0).click();
  await expect(menu(page)).toHaveCount(0);
  await expect(messages(page)).toHaveCount(4);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the conversation is there when its project opens again', async ({ page }) => {
  await open(page);
  await openProject(page);
  await ask(page, 'How thick is the base?');
  // Closed in the middle of a reply: the history says that it ended there.
  await page.evaluate(() => window.__acwMockCore?.scriptReply({ pieces: ['Because'], end: 'hang' }));
  await box(page).fill('Why?');
  await box(page).press('Enter');
  await expect(messages(page).last()).toHaveAttribute('data-state', 'streaming');
  // While it answers, the user stays: the menu says what to do first.
  await trigger(page).click();
  await expect(menu(page)).toContainText('still answering');
  await expect(fresh(page)).toBeDisabled();
  await expect(earlier(page).first()).toBeDisabled();
  await page.keyboard.press('Escape');

  await change(page, 'hinges');
  await expect(messages(page)).toHaveCount(0);
  await trigger(page).click();
  await expect(earlier(page)).toHaveCount(0);
  await page.keyboard.press('Escape');

  await change(page, 'gearbox');
  await expect(messages(page)).toHaveCount(4);
  await expect(messages(page).nth(1)).toContainText('How thick is the base?');
  await expect(messages(page).last()).toHaveAttribute('data-state', 'interrupted');
  await expect(messages(page).last()).toContainText('The project was closed before this reply ended.');
  await ask(page, 'Go on.');
  await expect(messages(page)).toHaveCount(6);
});

test('an image is named in the history, not kept', async ({ page }) => {
  await open(page);
  await openProject(page);
  await page.evaluate(() =>
    window.__acwMockCore?.pickImage({ name: 'blueprint.png', media_type: 'image/png', bytes: 1_000 }),
  );
  await assistant(page).getByRole('button', { name: 'Attach' }).click();
  await ask(page, 'Build this.');
  await expect(messages(page).first()).toContainText('blueprint.png');
  await expect(messages(page).first()).not.toContainText('not kept');
  await change(page, 'hinges');
  await change(page, 'gearbox');
  await expect(messages(page).first()).toContainText('blueprint.png');
  await expect(messages(page).first()).toContainText('not kept');
});

test('the arrow keys move in the menu, and the palette goes to a conversation', async ({ page }) => {
  await open(page);
  await openProject(page);
  await ask(page, 'How thick is the base?');
  await trigger(page).click();
  await fresh(page).click();
  await expect(messages(page)).toHaveCount(0);
  await ask(page, 'How wide is the lid?');

  await trigger(page).focus();
  await page.keyboard.press('Enter');
  await expect(fresh(page)).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(earlier(page).nth(0)).toBeFocused();
  await page.keyboard.press('End');
  await expect(earlier(page).nth(1)).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(fresh(page)).toBeFocused();
  await page.keyboard.press('ArrowUp');
  await page.keyboard.press('Enter');
  await expect(messages(page).first()).toContainText('How thick is the base?');

  // NF-20: the same from the palette, by the first request.
  await page.keyboard.press('Control+k');
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  await palette.getByRole('combobox').fill('wide is the lid');
  await page.keyboard.press('Enter');
  await expect(messages(page).first()).toContainText('How wide is the lid?');
  await page.keyboard.press('Control+k');
  await palette.getByRole('combobox').fill('New conversation');
  await page.keyboard.press('Enter');
  await expect(messages(page)).toHaveCount(0);
  expect(await calls(page, 'chat_new')).toBe(2);
});

test('the panel says when a conversation is not saved, cannot be read, or came from elsewhere', async ({ page }) => {
  await open(page);
  await openProject(page);
  await ask(page, 'How thick is the base?');
  await expect(assistant(page).getByTestId('chat-not-kept')).toHaveCount(0);
  await page.evaluate(() => window.__acwMockCore?.failChatSaves('the disk is full'));
  await expect(assistant(page).getByTestId('chat-not-kept')).toContainText('not being saved');
  await expect(assistant(page).getByTestId('chat-not-kept')).toHaveAttribute('title', 'the disk is full');
  await page.evaluate(() => window.__acwMockCore?.failChatSaves(null));
  await expect(assistant(page).getByTestId('chat-not-kept')).toHaveCount(0);

  await page.evaluate(() => window.__acwMockCore?.foreignChat());
  await expect(assistant(page).getByTestId('chat-foreign')).toContainText('no record of writing this conversation');

  await trigger(page).click();
  await fresh(page).click();
  await expect(assistant(page).getByTestId('chat-foreign')).toHaveCount(0);
  await page.evaluate(async () => {
    const core = window.__acwMockCore!;
    const id = (await core.invoke('project_snapshot')).slices.chats.items[0]!.id;
    core.breakChat(id, 'line 2 is not a step');
  });
  await trigger(page).click();
  await expect(earlier(page).first()).toHaveAttribute('aria-disabled', 'true');
  await expect(earlier(page).first()).toContainText('Cannot be read');
  // The reason is in the entry, where the keyboard reaches it.
  await page.keyboard.press('End');
  await expect(earlier(page).first()).toBeFocused();
  await expect(earlier(page).first()).toContainText('line 2 is not a step');
  await page.keyboard.press('Enter');
  expect(await calls(page, 'chat_open')).toBe(0);
});

test('leaving a conversation that cannot be saved asks first', async ({ page }) => {
  await open(page);
  await openProject(page);
  await ask(page, 'How thick is the base?');
  await page.evaluate(() => window.__acwMockCore?.failChatSaves('the disk is full'));
  const question = menu(page).getByTestId('chat-leaving');
  const stay = menu(page).getByRole('menuitem', { name: 'Stay in this conversation' });
  const leave = menu(page).getByRole('menuitem', { name: 'Leave it and lose what is not saved' });

  await trigger(page).click();
  await fresh(page).click();
  await expect(question).toContainText('what is not saved is lost');
  await expect(stay).toBeFocused();
  await expect(earlier(page)).toHaveCount(0);
  await stay.click();
  await expect(menu(page)).toHaveCount(0);
  await expect(messages(page)).toHaveCount(2);

  // The menu starts over, and a pick from the palette asks too.
  await trigger(page).click();
  await expect(question).toHaveCount(0);
  await page.keyboard.press('Escape');
  await page.keyboard.press('Control+k');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('New conversation');
  await page.keyboard.press('Enter');
  await expect(question).toBeVisible();
  await page.keyboard.press('ArrowDown');
  await expect(leave).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(messages(page)).toHaveCount(0);
  await expect(box(page)).toBeFocused();
});
