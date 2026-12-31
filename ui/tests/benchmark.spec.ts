import { expect, test, type Page } from '@playwright/test';
import type { BenchmarkTask } from '../src/lib/core';
import { open } from './app';

// F-312: "Test this model" in Settings > AI providers. It names the cost
// before the click that starts a test, shows the test under way, stops it at
// any time, and sets the results side by side.

const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings' });
const card = (page: Page) => settings(page).getByRole('group', { name: 'How good is your model?', exact: true });
const cost = (page: Page) => card(page).getByTestId('model-test-cost');
const results = (page: Page, name = 'Results with five tasks') => card(page).getByRole('table', { name });
const calls = (page: Page, command: string) =>
  page.evaluate((name) => window.__acwMockCore?.calls.filter((c) => c.command === name).map((c) => c.args), command);

const SPACER: BenchmarkTask = { id: 'spacer', title: 'A spacer', group: 'simple', why: null, seconds: 70 };
const BLOCK: BenchmarkTask = { id: 'bearing-block', title: 'A block with a bearing', group: 'fits', why: 'wrong', seconds: 70 };
const LID: BenchmarkTask = { id: 'lid', title: 'A lid that fits', group: 'fits', why: null, seconds: 70 };
const TASKS = [SPACER, BLOCK, LID];

/** Opens the app with Claude through an API key, and a key saved for it. */
async function start(page: Page) {
  const watched = await open(page);
  await page.evaluate(async () => {
    const core = window.__acwMockCore!;
    await core.invoke('model_set', { provider: 'anthropic', model: 'claude-sonnet-5-5', base_url: null });
    await core.invoke('keys_save', { provider: 'anthropic', key: 'not-a-real-key' });
  });
  return watched;
}

/** Opens the settings at the AI providers. */
async function providers(page: Page) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await settings(page).getByRole('button', { name: 'AI providers' }).click();
}

/** Says to the mocked test that `task` ended, at `usd`. */
const ends = (page: Page, task: BenchmarkTask, usd: number) =>
  page.evaluate(([of, paid]) => window.__acwMockCore?.testModel((test) => test.ends(of, paid)), [task, usd] as const);

test('a paid model starts only with the click that names its cost', async ({ page }) => {
  const { errors, outside } = await start(page);
  await providers(page);
  const claude = settings(page).getByRole('group', { name: 'Claude with an API key', exact: true });
  await claude.getByRole('button', { name: 'Test this model' }).click();
  await expect(card(page)).toBeFocused();
  await expect(card(page).getByRole('button', { name: 'Five tasks' })).toHaveAttribute('aria-pressed', 'true');
  await expect(cost(page)).toContainText('Costs about $0.95. The test stops once it has cost $1.90.');
  await expect(cost(page)).toContainText('Takes about 7 minutes. This is a first guess');
  expect(await calls(page, 'benchmark_start')).toEqual([]);

  // The whole set names its own cost, in the text and on the button.
  await card(page).getByRole('button', { name: 'All 70 tasks' }).click();
  await expect(cost(page)).toContainText('Costs about $11.80. The test stops once it has cost $23.60.');
  await expect(cost(page)).toContainText('Takes about 83 minutes.');
  await expect(card(page).getByRole('button', { name: 'Start for about $11.80' })).toBeEnabled();
  expect(await calls(page, 'benchmark_start')).toEqual([]);

  await card(page).getByRole('button', { name: 'Five tasks' }).click();
  await card(page).getByRole('button', { name: 'Start for about $0.95' }).click();
  await expect(card(page).getByRole('progressbar', { name: 'Test of Sonnet 5.5' })).toBeVisible();
  const [asked, ...more] = (await calls(page, 'benchmark_start')) as { [key: string]: unknown }[];
  expect(more).toEqual([]);
  expect(asked).toMatchObject({ provider: 'anthropic', model: 'claude-sonnet-5-5', set: 'short' });
  expect(asked?.about_usd).toBeCloseTo(0.95);
  expect(asked?.stop_at_usd).toBeCloseTo(1.9);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a test shows how far it is, stops, and keeps the tasks that ended', async ({ page }) => {
  const { errors } = await start(page);
  await providers(page);
  await card(page).getByRole('button', { name: 'Start for about $0.95' }).click();
  await expect(card(page).getByRole('status')).toHaveText('0 of 5 tasks done, 0 passed');
  await expect(card(page)).toContainText('The model is getting ready.');
  await page.evaluate(() => window.__acwMockCore?.testModel((test) => test.works('A spacer')));
  await expect(card(page)).toContainText('Now: A spacer');
  await ends(page, SPACER, 0.2);
  await ends(page, BLOCK, 0.3);
  await expect(card(page).getByRole('status')).toHaveText('2 of 5 tasks done, 1 passed');
  await expect(card(page)).toContainText('$0.50 so far, stops at $1.90');
  await expect(card(page)).toContainText('About 4 minutes left');

  // It goes on behind the closed settings, and the status bar leads back.
  await page.keyboard.press('Escape');
  await expect(settings(page)).toBeHidden();
  await page.getByRole('button', { name: 'Model test: 2 of 5' }).click();
  await expect(card(page)).toBeInViewport();
  await card(page).getByRole('button', { name: 'Stop the test' }).click();
  await expect(card(page).getByRole('status')).toHaveText('The test is stopping.');
  await expect(card(page).getByRole('button', { name: 'Stop the test' })).toBeDisabled();
  await page.evaluate(() => window.__acwMockCore?.testModel((test) => test.over('user')));
  await expect(card(page).getByRole('progressbar')).toBeHidden();
  const row = results(page).getByRole('row', { name: /^Sonnet 5\.5/ });
  await expect(row).toContainText('1 of 2');
  await expect(row).toContainText('$0.50');
  await expect(card(page)).toContainText('2 of 5 tasks ran. You stopped the test.');
  // The next one goes by what this one took.
  await expect(cost(page)).toContainText('as fast as this model was in its last test');
  await expect(page.getByRole('button', { name: /^Model test:/ })).toBeHidden();
  expect(errors).toEqual([]);
});

test('results stand side by side, with their details, until they are removed', async ({ page }) => {
  await start(page);
  await page.evaluate((tasks) => {
    window.__acwMockCore?.testModel((test) => {
      const run = { set: 'short' as const, of: 3, stopped: null };
      test.add({ ...run, started: '2026-12-28T09:00:00Z', provider: 'openai_compatible', model: 'qwen3-vl:8b', passed: 0, spent_usd: 0, tasks: tasks.map((t) => ({ ...t, why: 'unfinished' as const })) });
      test.add({ ...run, started: '2026-12-30T09:00:00Z', provider: 'anthropic', model: 'claude-sonnet-5-5', passed: 2, spent_usd: 0.84, tasks });
    });
  }, TASKS);
  await providers(page);
  const rows = results(page).getByRole('rowheader');
  await expect(rows).toHaveText([/^Sonnet 5\.5/, /^qwen3-vl:8b/]);
  const claude = results(page).locator('tbody').filter({ hasText: 'Sonnet 5.5' });
  await expect(claude.getByRole('row').first()).toContainText(/2 of 3.*3 of 36.*\$0\.84.*4 min/);
  await claude.getByText('Details').click();
  await expect(claude).toContainText('Parts with fits: 1 of 2');
  await expect(claude).toContainText('A block with a bearing: the part is not what was asked for');
  // The other set has results of its own.
  await card(page).getByRole('button', { name: 'All 70 tasks' }).click();
  await expect(card(page)).toContainText('No model was tested with these tasks yet.');
  await card(page).getByRole('button', { name: 'Five tasks' }).click();
  await claude.getByText('Details').click();
  await claude.getByRole('button', { name: 'Remove' }).click();
  await expect(rows).toHaveText([/^qwen3-vl:8b/]);
  expect(await calls(page, 'benchmark_remove')).toEqual([{ id: 2 }]);
});

test('a test that was stopped in its first task shows what it cost', async ({ page }) => {
  await start(page);
  await providers(page);
  await card(page).getByRole('button', { name: 'Start for about $0.95' }).click();
  await page.evaluate(() =>
    window.__acwMockCore?.testModel((test) => {
      test.pays(0.12);
      test.over('user');
    }),
  );
  await expect(results(page).getByRole('row', { name: /^Sonnet 5\.5/ })).toContainText('$0.12');
  await expect(card(page)).toContainText('0 of 5 tasks ran. You stopped the test.');
  await card(page).getByText('Details').click();
  await expect(card(page)).not.toContainText('Every task passed.');
  // It says nothing of the model's pace.
  await expect(cost(page)).toContainText('This is a first guess');
});

test('the card says why a model cannot be tested', async ({ page }) => {
  await start(page);
  await page.evaluate(() => window.__acwMockCore?.invoke('keys_remove', { provider: 'anthropic' }));
  await providers(page);
  await expect(cost(page)).toHaveText('Save an API key for this provider first, in its card above.');
  await expect(card(page).getByRole('button', { name: /^Start/ })).toBeDisabled();
  await card(page).getByRole('button', { name: 'Local' }).click();
  await expect(cost(page)).toHaveText('Name a model for this provider first, in its card above.');
  await expect(card(page).getByRole('button', { name: /^Start/ })).toBeDisabled();
});

test('the search finds the test of a model', async ({ page }) => {
  await start(page);
  await page.keyboard.press('Control+k');
  await page.keyboard.type('test a model');
  await expect(page.getByRole('option').first()).toContainText('Test how good a model is at designing parts');
  await page.keyboard.press('Enter');
  await expect(card(page)).toBeInViewport();
  // The model of the assistant is the one it starts with.
  await expect(card(page).getByRole('button', { name: 'Claude API' })).toHaveAttribute('aria-pressed', 'true');
});

test('a budget holds a test, and one that is used up lets none start', async ({ page }) => {
  await start(page);
  await page.evaluate(() => window.__acwMockCore?.invoke('budget_set', { provider: 'anthropic', usd: 1 }));
  await providers(page);
  await expect(cost(page)).toContainText('The test stops once it has cost $1.00.');
  await card(page).getByRole('button', { name: 'All 70 tasks' }).click();
  await expect(cost(page)).toContainText("The whole test costs about $11.80. This month's budget has $1.00 left, and the test stops once that is used up.");
  await page.evaluate(() => window.__acwMockCore?.addCosts('anthropic', '/projects/other', 100_000, 1));
  await expect(card(page).getByRole('button', { name: /^Start/ })).toBeDisabled();
});

test('a cost that changed since the window showed it starts nothing', async ({ page }) => {
  await start(page);
  const refused = await page.evaluate(() =>
    window.__acwMockCore!.invoke('benchmark_start', { provider: 'anthropic', model: 'claude-sonnet-5-5', set: 'short', about_usd: 0.1, stop_at_usd: 0.2 }).then(
      () => null,
      (failure: { code: string }) => failure.code,
    ),
  );
  expect(refused).toBe('benchmark_changed');
});

test('the test of a model speaks German', async ({ page }) => {
  await start(page);
  await page.getByRole('contentinfo', { name: 'Status' }).getByRole('button', { name: 'EN', exact: true }).click();
  await page.getByRole('button', { name: 'Einstellungen', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Einstellungen' });
  await dialog.getByRole('button', { name: 'KI-Anbieter' }).click();
  const test = dialog.getByRole('group', { name: 'Wie gut ist Ihr Modell?', exact: true });
  await expect(test).toContainText('Kostet etwa 0,95');
  await expect(test).toContainText('Dauert etwa 7 Minuten.');
  await expect(test).toContainText('Die Aufgaben und ihre Namen sind auf Englisch.');
  await expect(test.getByRole('button', { name: /^Für etwa 0,95.*starten$/ })).toBeEnabled();
});
