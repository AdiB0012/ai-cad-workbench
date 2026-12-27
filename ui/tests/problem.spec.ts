import { expect, test, type Page } from '@playwright/test';
import { MockProblems } from '../src/lib/core/mock-problems';
import type { CommandName, WindowInfo } from '../src/lib/core/types';
import { open } from './app';

// The problem report (F-121): the user reads it, decides whether the project
// comes along and saves one file. It is in Settings, on error messages and
// on the note after a crash. The texts are made up by the mocked core;
// crates/acw-app/tests/secrets.rs and problem_report.rs test the real ones.

const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings' });
const dialog = (page: Page) => page.getByRole('dialog', { name: 'Save a problem report' });
const text = (page: Page) => dialog(page).getByRole('tabpanel');
const button = (page: Page, name: string) => dialog(page).getByRole('button', { name, exact: true });
const lastRun = (page: Page) => page.getByRole('region', { name: "The app's last run" });
const REPORT = 'Save a problem report…';

function sent(page: Page, command: CommandName) {
  return page.evaluate(
    (c) => window.__acwMockCore?.calls.filter((call) => call.command === c).map((call) => call.args) ?? [],
    command,
  );
}

async function openGearbox(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
  return opened;
}

test('Settings saves a report that the user reads first, and nothing leaves the app', async ({ page }) => {
  const { errors, outside } = await open(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await settings(page).getByRole('button', { name: REPORT }).click();

  // The window tells what only it knows.
  await expect(text(page)).toContainText('window 1440 x 900 at scale 1, language en');
  const [asked] = (await sent(page, 'problem_report')) as { window: WindowInfo }[];
  expect(asked?.window.graphics).toContain('SwiftShader');
  // Every text of the file is there to the last sign, also one that is
  // longer than the dialog; nothing is saved meanwhile (AC-24).
  const { files } = new MockProblems().report(asked!.window, null);
  const tabs = ['Overview', 'Errors', 'Last tool calls', 'Geometry worker'];
  await expect(dialog(page).getByRole('tab')).toHaveText(tabs);
  expect(files).toHaveLength(tabs.length);
  for (const [index, name] of tabs.entries()) {
    await dialog(page).getByRole('tab', { name, exact: true }).click();
    await expect(text(page)).toHaveAccessibleName(name);
    expect(await text(page).locator('pre').textContent()).toBe(files[index]?.text);
  }
  expect(await sent(page, 'problem_report_save')).toEqual([]);
  // No project is open, so there is none to add.
  await expect(dialog(page).getByRole('checkbox')).toHaveCount(0);

  await button(page, 'Save…').click();
  await expect(dialog(page).getByText('Saved, 5 KB. Nothing was sent.')).toBeVisible();
  expect(await sent(page, 'problem_report_save')).toEqual([
    { title: 'Save the problem report', filter: 'Zip file', project: false },
  ]);
  await button(page, 'Show in folder').click();
  await expect.poll(async () => (await sent(page, 'problem_report_show')).length).toBe(1);
  // The report stood over the settings, which are still there.
  await button(page, 'Close').click();
  await expect(dialog(page)).toHaveCount(0);
  await expect(settings(page).getByRole('button', { name: REPORT })).toBeFocused();
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the project comes along only when the user wants it', async ({ page }) => {
  const { errors } = await openGearbox(page);
  // The palette lists it too (NF-20).
  await page.keyboard.press('Control+k');
  await page.getByRole('combobox').fill('went wrong');
  await page.keyboard.press('Enter');
  const add = dialog(page).getByRole('checkbox', { name: 'Add the project “gearbox”' });
  await expect(add).not.toBeChecked();
  await expect(dialog(page)).toContainText('6 files, 21 KB. Conversations, logs, exports, pictures and models stay out.');
  await add.check();
  // Each file that comes along is named (AC-24).
  const [asked] = (await sent(page, 'problem_report')) as { window: WindowInfo }[];
  const { project: part } = new MockProblems().report(asked!.window, 'gearbox');
  expect(part?.files).toHaveLength(6);
  await expect(dialog(page).getByRole('list', { name: "The project's files" }).getByRole('listitem')).toHaveText(part!.files);
  await expect(dialog(page)).toContainText('Not in it: reference/side_view.png');

  // The user closes the system's dialog: no file, and no word of one.
  await page.evaluate(() => window.__acwMockCore?.saveReportAs(null));
  await button(page, 'Save…').click();
  await expect.poll(() => sent(page, 'problem_report_save')).toHaveLength(1);
  await expect(button(page, 'Save…')).toBeEnabled();
  await expect(dialog(page).getByText(/^Saved/)).toHaveCount(0);

  await page.evaluate(() => window.__acwMockCore?.saveReportAs({ bytes: 26_400 }));
  await button(page, 'Save…').click();
  await expect(dialog(page).getByText('Saved, 26 KB. Nothing was sent.')).toBeVisible();
  expect((await sent(page, 'problem_report_save')).map((args) => (args as { project: boolean }).project)).toEqual([true, true]);
  // Another choice is another file: the saved one no longer matches.
  await add.uncheck();
  await expect(dialog(page).getByText(/^Saved/)).toHaveCount(0);
  // Escape leaves it.
  await page.keyboard.press('Escape');
  await expect(dialog(page)).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('an error message offers the report, and the app’s log keeps the error', async ({ page }) => {
  const { errors } = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/nothing-here'));
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('alert')).toContainText('This folder holds no project.');
  expect(await sent(page, 'problem_note')).toEqual([
    { text: expect.stringMatching(/^project_open failed: not_a_project: /) },
  ]);
  await page.locator('.centre').getByRole('button', { name: REPORT }).click();
  await expect(text(page)).toContainText('problem report of');
  // No shortcut reaches the window behind it.
  await page.keyboard.press('Control+b');
  await expect(project(page)).toHaveCount(1);
  await button(page, 'Cancel').click();
  // The error is still there.
  await expect(page.getByRole('alert')).toContainText('This folder holds no project.');
  expect(errors).toEqual([]);
});

test('a crash of the geometry worker offers the report where it shows', async ({ page }) => {
  await openGearbox(page);
  await page.evaluate(() => window.__acwMockCore?.crashOn('motor_mount', 'the geometry worker crashed'));
  const checks = page.getByRole('region', { name: 'Checks and history' });
  await expect(checks.locator('.error')).toBeVisible();
  await checks.getByRole('button', { name: REPORT }).click();
  await expect(dialog(page)).toBeVisible();
});

test('Escape closes the report alone and keeps the open form of a tool behind it', async ({ page }) => {
  await openGearbox(page);
  await page.getByRole('toolbar', { name: 'Design tools' }).getByRole('button', { name: 'Fillet' }).click();
  const form = page.getByRole('dialog', { name: 'Fillet', exact: true });
  await expect(form).toBeVisible();
  await page.keyboard.press('Control+k');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('problem report');
  await page.keyboard.press('Enter');
  await expect(text(page)).toContainText('problem report of');
  await page.keyboard.press('Escape');
  await expect(dialog(page)).toHaveCount(0);
  await expect(form).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(form).toHaveCount(0);
});

test('a reply that failed offers the report', async ({ page }) => {
  await openGearbox(page);
  await page.evaluate(() =>
    window.__acwMockCore?.scriptReply({ pieces: [], end: { fail: { code: 'model_garbled', detail: 'no JSON' } } }),
  );
  const assistant = page.getByRole('complementary', { name: 'Assistant', exact: true });
  await assistant.getByRole('textbox').fill('Make the base thicker');
  await assistant.getByRole('textbox').press('Enter');
  await expect(assistant.getByRole('alert')).toContainText("The model's answer could not be read.");
  await assistant.getByRole('button', { name: REPORT }).click();
  await expect(dialog(page)).toBeVisible();
});

test('after a crash the app says so and offers the report, and a saved one closes the note', async ({ page }) => {
  const { errors } = await open(page);
  await expect(lastRun(page)).toHaveCount(0);
  await page.evaluate(() => window.__acwMockCore?.startAfter({ started: '2026-12-23T10:00:00Z', crashed: true }));
  await expect(lastRun(page)).toContainText('The app crashed last time.');
  await expect(lastRun(page)).toContainText('Dec 23, 2026');
  await lastRun(page).getByRole('button', { name: REPORT }).click();
  await expect(text(page)).toBeVisible();
  // Reading it is not saving it: the note stays.
  await button(page, 'Cancel').click();
  await expect(lastRun(page)).toBeVisible();
  await lastRun(page).getByRole('button', { name: REPORT }).click();
  await button(page, 'Save…').click();
  await expect(dialog(page).getByText(/^Saved/)).toBeVisible();
  await expect(lastRun(page)).toHaveCount(0);
  await button(page, 'Close').click();

  // Without a crash of the app, it does not claim one.
  await page.evaluate(() => window.__acwMockCore?.startAfter({ started: '2026-12-23T10:00:00Z', crashed: false }));
  await expect(lastRun(page)).toContainText('The app did not close normally last time.');
  await lastRun(page).getByRole('button', { name: 'Close this note' }).click();
  await expect(lastRun(page)).toHaveCount(0);
  expect(await sent(page, 'problem_dismiss')).toHaveLength(2);
  expect(errors).toEqual([]);
});

test('the note after a crash is on the start page too, and an error there offers the report', async ({ page }) => {
  const { errors } = await open(page);
  await page.evaluate(() => {
    const opened = { opened_at: '2026-12-22T10:46:30Z', opened_before: null, picture: null, missing: false };
    window.__acwMockCore?.recent([
      { folder: '/projects/gearbox', name: 'gearbox', ...opened },
      { folder: '/projects/car', name: 'car', ...opened },
    ], ['/projects/car']);
    window.__acwMockCore?.startAfter({ started: '2026-12-23T10:00:00Z', crashed: true });
  });
  const start = page.getByRole('main', { name: 'Your projects' });
  await expect(start.getByRole('region', { name: "The app's last run" })).toContainText('The app crashed last time.');
  await expect(lastRun(page)).toHaveCount(1);
  await lastRun(page).getByRole('button', { name: REPORT }).click();
  await expect(text(page)).toContainText('problem report of');
  await button(page, 'Cancel').click();

  await start.getByRole('button', { name: 'car: folder not found. Try again' }).click();
  await expect(start.getByRole('alert')).toBeVisible();
  await start.locator('.failure', { has: page.getByRole('alert') }).getByRole('button', { name: REPORT }).click();
  await expect(dialog(page)).toBeVisible();
  await button(page, 'Cancel').click();

  // The note goes along to the open project, and its button still works.
  await start.getByRole('button', { name: 'Open gearbox' }).click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
  await expect(lastRun(page)).toHaveCount(1);
  await lastRun(page).getByRole('button', { name: 'Close this note' }).click();
  await expect(lastRun(page)).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('the dialog says what it waits for, what it could not look for, and why it did not save', async ({ page }) => {
  await open(page);
  await page.evaluate(() => {
    const core = window.__acwMockCore!;
    core.checkReportKeys(false);
    core.saveReportAs({ code: 'io', detail: 'no space left on the disk' });
    (window as unknown as { go: () => void }).go = core.hold('problem_report');
  });
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await settings(page).getByRole('button', { name: REPORT }).click();
  await expect(dialog(page).getByText('Putting the report together…')).toBeVisible();
  await expect(button(page, 'Save…')).toBeDisabled();
  await page.evaluate(() => (window as unknown as { go: () => void }).go());
  await expect(dialog(page)).toContainText('The system keychain did not answer');
  await button(page, 'Save…').click();
  await expect(dialog(page).getByRole('alert')).toContainText('The files could not be read or written.');
  await expect(dialog(page).getByRole('alert')).toContainText('no space left on the disk');
  // It does not offer itself again.
  await expect(dialog(page).getByRole('button', { name: REPORT })).toHaveCount(0);
});

test('an error nobody caught in the window goes into the app’s log', async ({ page }) => {
  await open(page);
  await page.evaluate(() => {
    setTimeout(() => {
      throw new TypeError('the plate is gone');
    });
    void Promise.reject(new Error('the view is gone'));
  });
  await expect.poll(async () => (await sent(page, 'problem_note')).length).toBe(2);
  const notes = JSON.stringify(await sent(page, 'problem_note'));
  expect(notes).toContain('TypeError: the plate is gone');
  expect(notes).toContain('unhandled: Error: the view is gone');
});
