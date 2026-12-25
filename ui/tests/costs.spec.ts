import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// F-305: the conversation's cost in the assistant panel's head, each provider's
// costs, budget and price in Settings, and a budget that warns first and
// then stops the assistant.

const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const messages = (page: Page) => assistant(page).getByRole('list', { name: 'Conversation' }).locator(':scope > li.message');
const cost = (page: Page) => assistant(page).getByTestId('session-cost');
const details = (page: Page) => page.getByRole('dialog', { name: 'Conversation cost' });
const row = (page: Page, id: string) => details(page).locator(`[data-cost="${id}"]`);
const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings' });
const warning = (page: Page) => assistant(page).getByTestId('cost-warning');

/** Opens the gearbox project with Claude through an API key. */
async function start(page: Page) {
  const watched = await open(page);
  await page.evaluate(async () => {
    const core = window.__acwMockCore!;
    core.pickFolder('/projects/gearbox');
    await core.invoke('model_set', { provider: 'anthropic', model: 'claude-sonnet-5-5', base_url: null });
  });
  await page
    .getByRole('complementary', { name: 'Project', exact: true })
    .getByRole('button', { name: 'Open project…' })
    .click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
  return watched;
}

async function send(page: Page, text: string) {
  const box = assistant(page).getByRole('textbox', { name: 'Message to the assistant' });
  await box.fill(text);
  await box.press('Enter');
}

async function card(page: Page, name: string) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await settings(page).getByRole('button', { name: 'AI providers' }).click();
  return settings(page).getByRole('group', { name, exact: true });
}

const calls = (page: Page, command: string) =>
  page.evaluate((name) => window.__acwMockCore?.calls.filter((c) => c.command === name).map((c) => c.args), command);

test('the panel shows what the conversation costs, and its details', async ({ page }) => {
  const { errors, outside } = await start(page);
  await expect(cost(page)).toHaveText('$0.00 this chat');
  await page.evaluate(() => {
    window.__acwMockCore?.addCosts('anthropic', '/projects/gearbox', 100_000, 3);
    window.__acwMockCore?.scriptReply({ pieces: ['4 mm.'], usage: { input_tokens: 60_000, output_tokens: 30_000 } });
  });
  await send(page, 'How thick is the base?');
  await expect(cost(page)).toHaveText('$0.42 this chat');

  await cost(page).click();
  await expect(cost(page)).toHaveAttribute('aria-expanded', 'true');
  await expect(row(page, 'request')).toContainText('$0.42 of $2.00');
  await expect(row(page, 'request')).toContainText('90,000 tokens');
  await expect(row(page, 'session')).toContainText('$0.42');
  await expect(row(page, 'project')).toContainText('$3.42');
  await expect(row(page, 'month')).toContainText('Claude API, December');
  await expect(row(page, 'month')).toContainText('190,000 tokens');
  await page.keyboard.press('Escape');
  await expect(details(page)).toBeHidden();
  await expect(cost(page)).toBeFocused();
  // A click outside closes the details, and they lead to the settings.
  await cost(page).click();
  await page.getByRole('banner').click({ position: { x: 5, y: 5 } });
  await expect(details(page)).toBeHidden();
  await cost(page).click();
  await details(page).getByRole('button', { name: 'AI providers' }).click();
  await expect(settings(page)).toBeVisible();
  await expect(details(page)).toBeHidden();
  await expect(settings(page).getByTestId('costs-anthropic')).toContainText('December: $3.42, 190,000 tokens');
  await expect(settings(page).getByTestId('costs-anthropic')).toContainText('Since the app started: $0.42');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a budget warns first, then stops the assistant until it is raised', async ({ page }) => {
  await start(page);
  const claude = await card(page, 'Claude with an API key');
  await expect(claude.getByLabel('Monthly budget')).toHaveValue('');
  await expect(claude.getByRole('button', { name: 'Save costs' })).toBeDisabled();
  await claude.getByLabel('Monthly budget').fill('1');
  await claude.getByRole('button', { name: 'Save costs' }).click();
  await expect(claude.getByTestId('budget-anthropic')).toHaveText('$0.00 used');
  await expect(claude.getByRole('button', { name: 'Save costs' })).toBeDisabled();
  expect(await calls(page, 'budget_set')).toEqual([{ provider: 'anthropic', usd: 1 }]);
  expect(await calls(page, 'price_set')).toEqual([]);
  await page.keyboard.press('Escape');
  await expect(warning(page)).toHaveCount(0);

  // The second reply starts once the test has seen the warning, which the end of the turn takes away.
  const goOn = await page.evaluateHandle(() => {
    let start = () => {};
    const after = new Promise<void>((resolve) => (start = resolve));
    const call = { id: 'c1', tool: 'measure', input: {}, state: 'ok', code: null, detail: null } as const;
    window.__acwMockCore?.scriptReply({
      pieces: ['Measuring.'],
      calls: [call],
      usage: { input_tokens: 25_000, output_tokens: 80_000 },
    });
    window.__acwMockCore?.scriptReply({
      pieces: ['Measuring once more.'],
      calls: [call],
      usage: { input_tokens: 50_000, output_tokens: 10_000 },
      after,
    });
    return start;
  });
  await send(page, 'Measure the base.');
  await expect(warning(page)).toContainText('Claude API: $0.85 of the $1.00 budget for December is used.');
  await goOn.evaluate((start) => start());
  await expect(messages(page).nth(2)).toHaveAttribute('data-state', 'limit');
  await expect(messages(page).nth(2)).toContainText(
    "The assistant stopped: the provider's budget of 1.00 US dollars for this month is used up.",
  );
  await expect(warning(page)).toContainText('the $1.00 budget for December is used up');

  // The next message is not sent, and stays in the box.
  await send(page, 'Go on.');
  await expect(page.getByRole('alert')).toContainText("This provider's budget for the month is used up.");
  await expect(messages(page)).toHaveCount(3);
  await expect(assistant(page).getByRole('textbox', { name: 'Message to the assistant' })).toHaveValue('Go on.');
  await warning(page).getByRole('button', { name: 'AI providers' }).click();
  await settings(page).getByRole('group', { name: 'Claude with an API key' }).getByLabel('Monthly budget').fill('5');
  await page.keyboard.press('Enter');
  await expect(settings(page).getByTestId('budget-anthropic')).toHaveText('$1.05 used');
  await page.keyboard.press('Escape');
  await expect(warning(page)).toHaveCount(0);
  await assistant(page).getByRole('button', { name: 'Send' }).click();
  await expect(messages(page).nth(4)).toHaveAttribute('data-state', 'done');
});

test('a typed amount stays as it is typed, and text that is no number is not saved', async ({ page }) => {
  await start(page);
  const claude = await card(page, 'Claude with an API key');
  const budget = claude.getByLabel('Monthly budget');
  const save = claude.getByRole('button', { name: 'Save costs' });
  await budget.pressSequentially('0.05');
  await expect(budget).toHaveValue('0.05');
  await budget.press('Enter');
  await expect(claude.getByTestId('budget-anthropic')).toBeVisible();
  expect(await calls(page, 'budget_set')).toEqual([{ provider: 'anthropic', usd: 0.05 }]);
  // No number is not "no budget".
  await budget.fill('');
  await budget.pressSequentially('5e');
  await expect(claude.getByRole('alert')).toContainText('Enter a number');
  await expect(save).toBeDisabled();
  await budget.press('Enter');
  expect(await calls(page, 'budget_set')).toHaveLength(1);
  await budget.fill('1e999');
  await expect(save).toBeDisabled();
  // A comma works as the decimal sign too. An empty field is no budget.
  await budget.fill('');
  await budget.pressSequentially('10,01');
  await budget.press('Enter');
  await expect(budget).toHaveValue('10.01');
  await budget.fill('');
  await save.click();
  await expect(claude.getByTestId('budget-anthropic')).toHaveCount(0);
  expect((await calls(page, 'budget_set'))?.slice(1)).toEqual([
    { provider: 'anthropic', usd: 10.01 },
    { provider: 'anthropic', usd: null },
  ]);
  const input = claude.getByLabel('Input', { exact: true });
  await input.fill('');
  await input.pressSequentially('0.075');
  await expect(input).toHaveValue('0.075');
  // The limits per request keep what is typed too (F-209).
  const cost = settings(page).getByLabel('Cost in US dollars');
  await cost.fill('');
  await cost.pressSequentially('0.05');
  await expect(cost).toHaveValue('0.05');
  await cost.fill('2 USD');
  const limits = settings(page).getByRole('group', { name: 'Limits per request' });
  await expect(limits.getByRole('alert')).toContainText('Enter a number');
  await expect(limits.getByRole('button', { name: 'Save limits' })).toBeDisabled();
});

test('a request near its cost limit warns while it runs', async ({ page }) => {
  await start(page);
  await page.evaluate(() => {
    const call = { id: 'c1', tool: 'measure', input: {}, state: 'ok', code: null, detail: null } as const;
    window.__acwMockCore?.scriptReply({ pieces: ['Measuring.'], calls: [call], usage: { input_tokens: 25_000, output_tokens: 160_000 } });
    window.__acwMockCore?.scriptReply({ pieces: ['Still at it.'], end: 'hang' });
  });
  await send(page, 'Measure everything.');
  await expect(warning(page)).toContainText('This request has used $1.65 of its limit of $2.00.');
  await assistant(page).getByRole('button', { name: 'Stop' }).click();
  await expect(warning(page)).toHaveCount(0);
});

test('Settings takes a price for a model, and goes back to the built-in one', async ({ page }) => {
  await start(page);
  const claude = await card(page, 'Claude with an API key');
  await expect(claude.getByTestId('price-anthropic')).toContainText('Built-in list price');
  await expect(claude.getByLabel('Input', { exact: true })).toHaveValue('2');
  await claude.getByLabel('Input', { exact: true }).fill('');
  await expect(claude.getByRole('alert')).toContainText('A price needs both numbers');
  await expect(claude.getByRole('button', { name: 'Save costs' })).toBeDisabled();
  await claude.getByLabel('Input', { exact: true }).fill('1.5');
  await claude.getByLabel('Output', { exact: true }).fill('20000');
  await claude.getByRole('button', { name: 'Save costs' }).click();
  await expect(claude.getByRole('alert')).toContainText('A price is outside its range.');
  await claude.getByLabel('Output', { exact: true }).fill('7.5');
  await claude.getByRole('button', { name: 'Save costs' }).click();
  await expect(claude.getByTestId('price-anthropic')).toContainText('You set this price.');
  await expect(claude.getByRole('alert')).toHaveCount(0);
  await claude.getByRole('button', { name: 'Use the built-in price' }).click();
  await expect(claude.getByTestId('price-anthropic')).toContainText('Built-in list price');
  await expect(claude.getByLabel('Output', { exact: true })).toHaveValue('10');
  expect((await calls(page, 'price_set'))?.at(-1)).toEqual({ provider: 'anthropic', model: 'claude-sonnet-5-5', price: null });
  expect(await calls(page, 'budget_set')).toEqual([]);

  // Claude on the plan costs nothing per token: no budget and no price.
  const plan = settings(page).getByRole('group', { name: 'Claude with your plan', exact: true });
  await expect(plan.getByTestId('costs-claude_code')).toContainText('no cost per token');
  await expect(plan.getByLabel('Monthly budget')).toHaveCount(0);
});

test('costs read in German', async ({ page }) => {
  await start(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await settings(page).getByRole('button', { name: 'Deutsch' }).click();
  await page.keyboard.press('Escape');
  const label = page.getByTestId('session-cost');
  await expect(label).toHaveText(/^0,00\s\$ im Gespräch\s*$/);
  await label.click();
  await expect(page.getByRole('dialog', { name: 'Kosten des Gesprächs' }).locator('[data-cost="month"]')).toContainText(
    'Claude-API, Dezember',
  );
});
