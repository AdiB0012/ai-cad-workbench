import { expect, test, type Page } from '@playwright/test';
import type { MockReply } from '../src/lib/core/mock';
import { open } from './app';

// Programs from outside, such as the user's own Claude Code (F-310, NF-15):
// the switch in Settings, Other programs, what the user copies there, the
// strip above the conversation while one is connected, and the button that
// cuts it off. In the conversation it stands where the assistant does.

const status = (page: Page) => page.getByRole('contentinfo', { name: 'Status' });
const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings' });
const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const strip = (page: Page) => assistant(page).getByRole('group', { name: 'Connected programs' });
const box = (page: Page) => assistant(page).getByRole('textbox', { name: 'Message to the assistant' });
const messages = (page: Page) => assistant(page).getByRole('list', { name: 'Conversation' }).locator(':scope > li.message');

/** Opens Settings, Other programs. */
async function openPrograms(page: Page) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await settings(page).getByRole('button', { name: 'Other programs' }).click();
}

/** Opens the gearbox project without a model of the app's own, with the switch on and Claude Code connected. */
async function connected(page: Page) {
  await page.evaluate(async () => {
    const core = window.__acwMockCore;
    core?.pickFolder('/projects/gearbox');
    core?.connectModel(null);
    await core?.invoke('clients_set_on', { on: true });
    core?.connectProgram('Claude Code');
  });
  await page
    .getByRole('complementary', { name: 'Project', exact: true })
    .getByRole('button', { name: 'Open project…' })
    .click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
}

/** Claude Code begins a piece of work, and `replies` are what it does. */
const begins = (page: Page, replies: MockReply[]) =>
  page.evaluate((scripts) => {
    scripts.forEach((script) => window.__acwMockCore?.scriptReply(script));
    window.__acwMockCore?.programBegins('Claude Code', 'Make the base thicker');
  }, replies);

const call = (tool: string, input: unknown) => ({ id: `mcp-${tool}`, tool, input, state: 'ok' as const, code: null, detail: null });
const PLAN = call('submit_plan', {
  summary: 'A thicker base plate',
  steps: ['Make the base 5 mm thick'],
  assertions: [{ id: 'thick', kind: 'size', part: 'motor_mount', axis: 'Z', min_mm: 4.9, max_mm: 5.1 }],
});

test('the switch lets programs in, and the page gives the user what connects them (NF-15)', async ({ page, context }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  const pasted = () => page.evaluate(() => navigator.clipboard.readText());
  const { errors, outside } = await open(page);
  await openPrograms(page);
  const toggle = settings(page).getByRole('button', { name: 'Let other programs work in the app' });
  const copy = (group: string, nth = 0) => settings(page).getByRole('group', { name: group }).getByRole('button', { name: 'Copy' }).nth(nth);
  // Off by default: nothing listens, so there is no address and no token.
  await expect(toggle).toHaveAttribute('aria-pressed', 'false');
  await expect(settings(page)).toContainText('Off. No program can connect.');
  await expect(copy('Another program')).toBeDisabled();
  await expect(copy('Another program', 1)).toBeDisabled();

  await toggle.click();
  await expect(toggle).toHaveAttribute('aria-pressed', 'true');
  await expect(settings(page)).toContainText('On. Only programs on this computer can connect.');
  await copy('Claude Code').click();
  await expect(settings(page).getByRole('group', { name: 'Claude Code' })).toContainText('Copied');
  expect(await pasted()).toBe('claude mcp add --scope user ai-cad-workbench "--" "/apps/AI CAD Workbench" --mcp');
  await copy('Claude Desktop').click();
  await expect.poll(async () => JSON.parse(await pasted()).mcpServers).toEqual({ 'ai-cad-workbench': { command: '/apps/AI CAD Workbench', args: ['--mcp'] } });
  const other = settings(page).getByRole('group', { name: 'Another program' });
  await expect(other).toContainText('http://127.0.0.1:41234/mcp');
  await copy('Another program').click();
  await expect.poll(pasted).toBe('http://127.0.0.1:41234/mcp');
  // The token goes to the clipboard alone (NF-13).
  await copy('Another program', 1).click();
  await expect.poll(pasted).toBe('mock-token-of-port-41234');
  await expect(settings(page)).not.toContainText('mock-token');

  // Who is connected, and the way to cut it off: the switch is off then.
  await page.evaluate(() => window.__acwMockCore?.connectProgram('Claude Code'));
  await expect(settings(page).getByRole('list', { name: 'Connected programs' })).toHaveText(/Claude Code is connected/);
  await settings(page).getByRole('button', { name: 'Disconnect' }).click();
  await expect(settings(page).getByRole('list', { name: 'Connected programs' })).toHaveCount(0);
  await expect(toggle).toHaveAttribute('aria-pressed', 'false');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the page says why no program can connect', async ({ page }) => {
  await open(page);
  await openPrograms(page);
  await settings(page).getByRole('button', { name: 'Let other programs work in the app' }).click();
  await page.evaluate(() => window.__acwMockCore?.failPrograms({ unkept: 'no secret service runs' }));
  await expect(settings(page).getByRole('alert')).toContainText(/Claude Code and Claude Desktop cannot connect as described below.*no secret service runs/);
  await page.evaluate(() => window.__acwMockCore?.failPrograms({ error: 'no port is free' }));
  await expect(settings(page)).toContainText('The app could not open the connection.');
  await expect(settings(page).getByRole('alert')).toHaveText('no port is free');
  // Something broke, so the problem report is offered beside it (F-121).
  await expect(settings(page).getByRole('group', { name: 'Connection' }).getByRole('button', { name: 'Save a problem report' })).toBeVisible();
  await page.evaluate(() => window.__acwMockCore?.failPrograms({}));
  await page.evaluate(() => window.__acwMockCore?.invoke('privacy_set_local_only', { on: true }));
  await expect(settings(page)).toContainText('Local-only mode is on, so no program can connect');
});

test('a program works in the conversation under the same approval as the assistant (F-310)', async ({ page }) => {
  const { errors, outside } = await open(page);
  await expect(strip(page)).toHaveCount(0);
  const barAlone = await status(page).boundingBox();
  await connected(page);
  await expect(strip(page)).toContainText('Claude Code is connected.');
  await expect(assistant(page)).toContainText('Say in Claude Code what to build.');
  await expect(status(page).getByRole('button', { name: 'Claude Code connected' })).toBeVisible();
  // The sign fits the bar, so nothing above it moves.
  expect((await status(page).boundingBox())?.height).toBe(barAlone?.height);
  // No model of the app's own is connected, and nobody waits: nothing to write to.
  await expect(box(page)).toBeDisabled();

  await begins(page, [{ pieces: [], calls: [PLAN] }]);
  await expect(strip(page)).toContainText('Claude Code works here. What you answer and allow goes to it.');
  // What it asked for is not the user's message.
  await expect(messages(page).nth(0)).toHaveText(/Task from Claude Code\s*Make the base thicker/);
  await expect(messages(page).nth(0)).not.toContainText('You:');
  await expect(messages(page).nth(1)).toHaveText(/^\s*Assistant:\s*Claude Code/);
  // The plan waits for the user, whose words go to the program too.
  await expect(box(page)).toBeEnabled();
  await expect(box(page)).toHaveAttribute('placeholder', 'Write to Claude Code');
  await page.evaluate(
    (set) => {
      window.__acwMockCore?.scriptReply({ pieces: [], calls: [set] });
      window.__acwMockCore?.scriptReply({ pieces: ['The base is 5 mm thick now.'] });
    },
    call('set_parameter', { name: 'base_t', value: '5 mm' }),
  );
  await assistant(page).getByRole('button', { name: 'Approve' }).click();
  await expect(messages(page).last()).toContainText('The base is 5 mm thick now.');
  // Each call is a reply of its own: the name stands above the first of a row, and a screen reader hears it at each.
  const name = (nth: number) => messages(page).nth(nth).locator('.from');
  await expect(messages(page).nth(-2)).toContainText('set_parameter');
  await expect(name(-2)).not.toHaveClass(/who/);
  await expect(name(-1)).toHaveClass(/who/);
  await expect(name(-1)).toContainText('Claude Code');
  // Its change is a preview until the user accepts it.
  await expect(strip(page)).toContainText('Claude Code works here.');
  await assistant(page).getByRole('button', { name: 'Accept' }).first().click();
  await expect(strip(page)).toContainText('Claude Code is connected.');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the card of a call names the program, and Disconnect ends its work', async ({ page }) => {
  await open(page);
  await connected(page);
  const exporting = call('export', { part: 'motor_mount', format: 'step' });
  await begins(page, [{ pieces: [], calls: [exporting], confirm: { call: exporting.id, why: 'after_outside_text' } }]);
  const card = messages(page).nth(1).getByRole('group', { name: 'A tool waits for your OK' });
  await expect(card).toContainText('Claude Code wants to run export. The app does not know what this program has read');
  await strip(page).getByRole('button', { name: 'Disconnect' }).click();
  await expect(card).toHaveCount(0);
  await expect(strip(page)).toHaveCount(0);
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'stopped');
  await expect(status(page)).not.toContainText('Claude Code connected');
});

test('a program that leaves in the middle ends its work, and the window says so', async ({ page }) => {
  await open(page);
  await connected(page);
  await begins(page, []);
  await expect(messages(page).nth(1)).toHaveAttribute('data-state', 'streaming');
  await page.evaluate(() => window.__acwMockCore?.leaveProgram('Claude Code'));
  await expect(messages(page).nth(1).getByRole('alert')).toContainText('The program disconnected from the app, so its work ended here.');
  // Nothing broke, so there is no problem report to save.
  await expect(messages(page).nth(1).getByRole('button', { name: 'Save a problem report' })).toHaveCount(0);
  await expect(strip(page)).toHaveCount(0);
  await expect(box(page)).toBeDisabled();
});

test('the sign in the status bar opens the settings, in German too (NF-19)', async ({ page }) => {
  await open(page);
  await connected(page);
  await status(page).getByRole('button', { name: 'Claude Code connected' }).click();
  await expect(settings(page).getByRole('heading', { level: 3 })).toHaveText('Other programs');
  await page.keyboard.press('Escape');
  await page.evaluate(() => window.__acwMockCore?.connectProgram('Claude Desktop'));
  await status(page).getByRole('button', { name: '2 programs connected' }).waitFor();
  await status(page).getByRole('button', { name: 'EN', exact: true }).click();
  await expect(page.getByRole('group', { name: 'Verbundene Programme' })).toContainText('Claude Code und Claude Desktop sind verbunden.');
});
