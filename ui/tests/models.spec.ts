import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// The model (F-300): Settings, AI providers picks the adapter and the model
// the assistant talks to. The conversation goes on with the new model
// (UC-08). The window sends the pick to the core, which keeps it.

const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings' });
const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const messages = (page: Page) =>
  assistant(page).getByRole('list', { name: 'Conversation' }).locator(':scope > li.message');

async function providers(page: Page) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await settings(page).getByRole('button', { name: 'AI providers' }).click();
  return settings(page).getByRole('group', { name: 'Model', exact: true });
}

function modelCalls(page: Page) {
  return page.evaluate(() =>
    window.__acwMockCore?.calls.filter((c) => c.command === 'model_set').map((c) => c.args),
  );
}

test('a local model is picked, then a cloud one, and the conversation goes on', async ({ page }) => {
  const { errors, outside } = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await page
    .getByRole('complementary', { name: 'Project', exact: true })
    .getByRole('button', { name: 'Open project…' })
    .click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
  const box = assistant(page).getByRole('textbox', { name: 'Message to the assistant' });
  await box.fill('What colour is the plate?');
  await box.press('Enter');
  await expect(messages(page)).toHaveCount(2);
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'done');

  const model = await providers(page);
  await expect(settings(page).getByTestId('model-in-use')).toHaveText('In use: Mock model');
  // The form starts on Anthropic, with the core's default model.
  await expect(model.getByRole('button', { name: 'Anthropic' })).toHaveAttribute('aria-pressed', 'true');
  await expect(model.getByRole('textbox', { name: 'Model' })).toHaveValue('claude-opus-5-5');
  await expect(model.getByRole('textbox', { name: 'Server address' })).toHaveCount(0);

  await model.getByRole('button', { name: 'OpenAI-compatible' }).click();
  const address = model.getByRole('textbox', { name: 'Server address' });
  await expect(address).toHaveValue('http://localhost:11434/v1');
  await expect(model).toContainText('A key is sent only over https or to this computer.');
  const name = model.getByRole('textbox', { name: 'Model' });
  await expect(name).toHaveValue('');
  await expect(name).toHaveAttribute('placeholder', 'qwen3:8b');
  const use = model.getByRole('button', { name: 'Use this model' });
  await expect(use).toBeDisabled();
  await name.fill('qwen3:8b');
  await name.press('Enter');
  await expect(settings(page).getByTestId('model-in-use')).toHaveText('In use: qwen3:8b (OpenAI-compatible)');

  await model.getByRole('button', { name: 'Anthropic' }).click();
  await model.getByRole('textbox', { name: 'Model' }).fill('claude-sonnet-5-5');
  await use.click();
  await expect(settings(page).getByTestId('model-in-use')).toHaveText('In use: claude-sonnet-5-5 (Anthropic)');
  expect(await modelCalls(page)).toEqual([
    { provider: 'openai_compatible', model: 'qwen3:8b', base_url: 'http://localhost:11434/v1' },
    { provider: 'anthropic', model: 'claude-sonnet-5-5', base_url: null },
  ]);

  // The conversation is still there, and the panel names the new model.
  await page.keyboard.press('Escape');
  await expect(assistant(page).getByTestId('chat-model')).toHaveText('Model: claude-sonnet-5-5');
  await expect(messages(page)).toHaveCount(2);
  await expect(messages(page).nth(0)).toContainText('What colour is the plate?');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a pick the core refuses says why and keeps what was typed', async ({ page }) => {
  await open(page);
  const model = await providers(page);
  await model.getByRole('button', { name: 'OpenAI-compatible' }).click();
  const address = model.getByRole('textbox', { name: 'Server address' });
  await address.fill('localhost:11434');
  await model.getByRole('textbox', { name: 'Model' }).fill('qwen3:8b');
  await model.getByRole('button', { name: 'Use this model' }).click();
  await expect(model.getByRole('alert')).toContainText('That model cannot be used.');
  await expect(model.getByRole('alert')).toContainText('localhost:11434 is not an http or https address with a host');
  await expect(address).toHaveValue('localhost:11434');
  await expect(settings(page).getByTestId('model-in-use')).toHaveText('In use: Mock model');

  await address.fill('http://127.0.0.1:8000/v1');
  await address.press('Enter');
  await expect(model.getByRole('alert')).toHaveCount(0);
  await expect(settings(page).getByTestId('model-in-use')).toHaveText('In use: qwen3:8b (OpenAI-compatible)');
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
  const model = await providers(page);
  await model.getByRole('textbox', { name: 'Model' }).fill('claude-haiku-5-5');
  await model.getByRole('button', { name: 'Use this model' }).click();
  await expect(settings(page).getByTestId('model-in-use')).toHaveText('In use: claude-haiku-5-5 (Anthropic)');
  const alert = model.getByRole('alert');
  await expect(alert).toContainText('The model is in use, but the settings file could not be saved');
  await expect(alert).toContainText('Permission denied (os error 13)');
  await expect(model.getByRole('textbox', { name: 'Model' })).toHaveValue('claude-haiku-5-5');

  // Once the file can be written again, the next pick is kept.
  await page.evaluate(() => window.__acwMockCore?.failSettings(null));
  await model.getByRole('button', { name: 'Use this model' }).click();
  await expect(alert).toHaveCount(0);
});
