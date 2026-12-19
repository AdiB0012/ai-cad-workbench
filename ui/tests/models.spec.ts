import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// The model (F-300, F-313): the model menu beside Send switches the model
// and where it runs: Claude on the user's plan through Claude Code, Claude
// with an API key, or a local model. Settings, AI providers sets up each
// way in a card of its own. The conversation goes on with the new model
// (UC-08). The window sends each pick to the core, which keeps it.

const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings' });
const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const messages = (page: Page) =>
  assistant(page).getByRole('list', { name: 'Conversation' }).locator(':scope > li.message');
const trigger = (page: Page) => assistant(page).getByTestId('model-menu');
const menu = (page: Page) => page.getByRole('dialog', { name: 'Choose the model and where it runs' });

async function card(page: Page, name: string) {
  if (!(await settings(page).isVisible())) {
    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    await settings(page).getByRole('button', { name: 'AI providers' }).click();
  }
  return settings(page).getByRole('group', { name, exact: true });
}

function calls(page: Page, command: string) {
  return page.evaluate(
    (name) => window.__acwMockCore?.calls.filter((c) => c.command === name).map((c) => c.args),
    command,
  );
}

async function openGearbox(page: Page) {
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await page
    .getByRole('complementary', { name: 'Project', exact: true })
    .getByRole('button', { name: 'Open project…' })
    .click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
}

test('the model menu switches to Claude on the plan, then to a local model, and the conversation goes on', async ({
  page,
}) => {
  const { errors, outside } = await open(page);
  await openGearbox(page);
  const box = assistant(page).getByRole('textbox', { name: 'Message to the assistant' });
  await box.fill('What colour is the plate?');
  await box.press('Enter');
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'done');

  await expect(trigger(page)).toHaveText('Mock model');
  await trigger(page).click();
  // Claude Code is on this computer: the menu starts on the plan and asks
  // it once whether it is signed in.
  await expect(menu(page).getByRole('tab', { name: 'Claude plan' })).toHaveAttribute('aria-selected', 'true');
  await expect(menu(page)).toContainText('Claude Code 2.1.353 is signed in.');
  expect(await calls(page, 'claude_code_check')).toHaveLength(1);
  const plan = menu(page).getByRole('list', { name: 'Claude plan' });
  await expect(plan.getByRole('button')).toHaveText([/Opus 5\.5/, /Sonnet 5\.5/, /Haiku 5\.5/, /Fable 5\.2/]);
  await plan.getByRole('button', { name: 'Sonnet 5.5' }).click();
  await expect(menu(page)).toBeHidden();
  await expect(trigger(page)).toHaveText(/Sonnet 5\.5\s*Claude plan/);
  await expect(trigger(page)).toBeFocused();

  // The local server's models, asked for when the tab opens.
  await trigger(page).click();
  await expect(plan.getByRole('button', { name: 'Sonnet 5.5' })).toHaveAttribute('aria-pressed', 'true');
  await menu(page).getByRole('tab', { name: 'Local' }).click();
  await expect(menu(page)).toContainText('Models on http://localhost:11434/v1');
  const local = menu(page).getByRole('list', { name: 'Local' });
  await expect(local.getByRole('button')).toHaveText(['llama3.2:3b', 'qwen3-vl:8b']);
  await local.getByRole('button', { name: 'qwen3-vl:8b' }).click();
  await expect(trigger(page)).toHaveText(/qwen3-vl:8b\s*Local/);
  expect(await calls(page, 'model_set')).toEqual([
    { provider: 'claude_code', model: 'claude-sonnet-5-5', base_url: null },
    { provider: 'openai_compatible', model: 'qwen3-vl:8b', base_url: 'http://localhost:11434/v1' },
  ]);
  expect(await calls(page, 'models_discover')).toEqual([{ base_url: 'http://localhost:11434/v1' }]);

  // The conversation is still there.
  await expect(messages(page)).toHaveCount(2);
  await expect(messages(page).nth(0)).toContainText('What colour is the plate?');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the menu works from the keyboard and the palette', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await page.keyboard.press('Control+K');
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  await palette.getByRole('combobox').fill('Talk to Haiku 5.5 (Claude plan)');
  await page.keyboard.press('Enter');
  await expect(trigger(page)).toHaveText(/Haiku 5\.5\s*Claude plan/);

  await page.keyboard.press('Control+K');
  await palette.getByRole('combobox').fill('Choose the model and where it runs');
  await page.keyboard.press('Enter');
  await expect(menu(page)).toBeVisible();
  // The focus starts on the model in use; the arrows move through the list.
  const plan = menu(page).getByRole('list', { name: 'Claude plan' });
  await expect(plan.getByRole('button', { name: 'Haiku 5.5' })).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(plan.getByRole('button', { name: 'Fable 5.2' })).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(plan.getByRole('button', { name: 'Opus 5.5' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(trigger(page)).toHaveText(/Opus 5\.5\s*Claude plan/);
  await trigger(page).click();
  await page.keyboard.press('Escape');
  await expect(menu(page)).toBeHidden();
  await expect(trigger(page)).toBeFocused();
  // A click outside closes it too.
  await trigger(page).click();
  await page.getByRole('complementary', { name: 'Project', exact: true }).click({ position: { x: 100, y: 600 } });
  await expect(menu(page)).toBeHidden();
});

test('local-only mode turns off the models in the cloud, and the local ones stay', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await page.evaluate(() => window.__acwMockCore?.invoke('privacy_set_local_only', { on: true }));
  await trigger(page).click();
  await expect(menu(page)).toContainText('Local-only mode is on, so models in the cloud are off.');
  for (const name of ['Opus 5.5', 'Sonnet 5.5']) {
    await expect(menu(page).getByRole('button', { name })).toBeDisabled();
  }
  // Nothing asks Claude Code then.
  expect(await calls(page, 'claude_code_check')).toEqual([]);
  await menu(page).getByRole('tab', { name: 'Claude API' }).click();
  await expect(menu(page).getByRole('button', { name: 'Opus 5.5' })).toBeDisabled();
  await menu(page).getByRole('tab', { name: 'Local' }).click();
  await expect(menu(page).getByRole('button', { name: 'llama3.2:3b' })).toBeEnabled();
});

test('the menu says how to get Claude Code, and whether it is signed in', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await page.evaluate(() => window.__acwMockCore?.setClaudeCode(false, null));
  await trigger(page).click();
  await menu(page).getByRole('button', { name: 'Check again' }).click();
  await expect(menu(page)).toContainText('Claude Code is not on this computer. Install it from claude.com/code');
  await expect(menu(page).getByRole('button', { name: 'Opus 5.5' })).toBeDisabled();

  await page.evaluate(() => window.__acwMockCore?.setClaudeCode(true, false));
  await menu(page).getByRole('button', { name: 'Check again' }).click();
  await expect(menu(page)).toContainText('Claude Code 2.1.353 is not signed in. Run claude in a terminal');
  await expect(menu(page).getByRole('button', { name: 'Opus 5.5' })).toBeEnabled();

  await menu(page).getByRole('button', { name: 'Model settings…' }).click();
  await expect(menu(page)).toBeHidden();
  await expect(settings(page).getByRole('heading', { name: 'AI providers' })).toBeVisible();
  const plan = await card(page, 'Claude with your plan');
  await expect(plan).toContainText('Claude Code 2.1.353 is not signed in.');
});

test('each way to a model is set up in its own card', async ({ page }) => {
  const { errors, outside } = await open(page);
  const local = await card(page, 'Local model or other server');
  await expect(settings(page).getByTestId('model-in-use')).toHaveText('In use: Mock model');
  const address = local.getByRole('textbox', { name: 'Server address' });
  await expect(address).toHaveValue('http://localhost:11434/v1');
  await expect(local).toContainText('A key is sent only over https or to this computer.');
  await local.getByRole('button', { name: 'Find models' }).click();
  await expect(local).toContainText('Models on http://localhost:11434/v1');
  const name = local.getByRole('combobox', { name: 'Model' });
  await expect(name).toHaveValue('');
  await expect(name).toHaveAttribute('placeholder', 'qwen3:8b');
  const use = local.getByRole('button', { name: 'Use' });
  await expect(use).toBeDisabled();
  await name.fill('qwen3:8b');
  await name.press('Enter');
  await expect(settings(page).getByTestId('model-in-use')).toHaveText('In use: qwen3:8b (Local)');
  await expect(local).toContainText('In use');

  const api = await card(page, 'Claude with an API key');
  await expect(api.getByRole('combobox', { name: 'Model' })).toHaveValue('claude-opus-5-5');
  await api.getByRole('combobox', { name: 'Model' }).fill('claude-sonnet-5-5');
  await api.getByRole('button', { name: 'Use' }).click();
  await expect(settings(page).getByTestId('model-in-use')).toHaveText('In use: Sonnet 5.5 (Claude API)');

  const plan = await card(page, 'Claude with your plan');
  await expect(plan).toContainText('Claude Code 2.1.353 is signed in.');
  await plan.getByRole('button', { name: 'Use' }).click();
  await expect(settings(page).getByTestId('model-in-use')).toHaveText('In use: Opus 5.5 (Claude plan)');
  expect(await calls(page, 'model_set')).toEqual([
    { provider: 'openai_compatible', model: 'qwen3:8b', base_url: 'http://localhost:11434/v1' },
    { provider: 'anthropic', model: 'claude-sonnet-5-5', base_url: null },
    { provider: 'claude_code', model: 'claude-opus-5-5', base_url: null },
  ]);
  await page.keyboard.press('Escape');
  await expect(trigger(page)).toHaveText(/Opus 5\.5\s*Claude plan/);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a pick the core refuses says why and keeps what was typed', async ({ page }) => {
  await open(page);
  const local = await card(page, 'Local model or other server');
  const address = local.getByRole('textbox', { name: 'Server address' });
  await address.fill('localhost:11434');
  await local.getByRole('combobox', { name: 'Model' }).fill('qwen3:8b');
  await local.getByRole('button', { name: 'Use' }).click();
  await expect(local.getByRole('alert')).toContainText('That model cannot be used.');
  await expect(local.getByRole('alert')).toContainText('localhost:11434 is not an http or https address with a host');
  await expect(address).toHaveValue('localhost:11434');
  await expect(settings(page).getByTestId('model-in-use')).toHaveText('In use: Mock model');

  await address.fill('http://127.0.0.1:8000/v1');
  await local.getByRole('combobox', { name: 'Model' }).press('Enter');
  await expect(local.getByRole('alert')).toHaveCount(0);
  await expect(settings(page).getByTestId('model-in-use')).toHaveText('In use: qwen3:8b (Local)');
  await expect(address).toHaveValue('http://127.0.0.1:8000/v1');
});

test('without a model, the assistant panel leads to the AI providers settings', async ({ page }) => {
  await open(page);
  await page.evaluate(() => window.__acwMockCore?.connectModel(null));
  await assistant(page).getByRole('button', { name: 'AI providers' }).click();
  await expect(settings(page).getByRole('heading', { name: 'AI providers' })).toBeVisible();
  await expect(settings(page).getByTestId('model-in-use')).toHaveText('No model is picked yet.');
});

test('a pick the settings file cannot keep is used, and the settings say it will not last', async ({ page }) => {
  await open(page);
  await page.evaluate(() =>
    window.__acwMockCore?.failSettings({ code: 'io', detail: 'Permission denied (os error 13)' }),
  );
  const api = await card(page, 'Claude with an API key');
  await api.getByRole('combobox', { name: 'Model' }).fill('claude-haiku-5-5');
  await api.getByRole('button', { name: 'Use' }).click();
  await expect(settings(page).getByTestId('model-in-use')).toHaveText('In use: Haiku 5.5 (Claude API)');
  const alert = settings(page).getByRole('alert');
  await expect(alert).toContainText('The model is in use, but the settings file could not be saved');
  await expect(alert).toContainText('Permission denied (os error 13)');
  await expect(api.getByRole('combobox', { name: 'Model' })).toHaveValue('claude-haiku-5-5');

  // Once the file can be written again, the next pick is kept.
  await page.evaluate(() => window.__acwMockCore?.failSettings(null));
  await api.getByRole('button', { name: 'Use' }).click();
  await expect(alert).toHaveCount(0);
});
