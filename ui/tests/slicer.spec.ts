import { expect, test, type Page } from '@playwright/test';
import { called, open } from './app';

// Opening a part in the user's slicer with one click (F-509, spec section
// 4.8): the button in the part's row and in the next-step bar, what the row
// says when no slicer opened the file, and the slicer to use in Settings.
// The mocked computer has Bambu Studio; the core starts it, not the window.

const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const bottom = (page: Page) => page.getByRole('region', { name: 'Checks and history' });
const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings' });
const slicers = (page: Page) => settings(page).getByRole('region', { name: 'Slicer' });
const row = (page: Page, name: string | RegExp) => slicers(page).getByRole('listitem').filter({ hasText: name });
const select = (page: Page, part: string) => project(page).getByRole('button', { name: called(part), exact: true }).click();
const status = (page: Page) => project(page).locator('.status').first();

async function openGearbox(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
  return opened;
}

async function openSettings(page: Page) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await settings(page).getByRole('button', { name: 'Printers and calibration' }).click();
  await expect(slicers(page)).toBeVisible();
}

function calls(page: Page, command: string) {
  return page.evaluate(
    (name) => window.__acwMockCore?.calls.filter((call) => call.command === name).map((call) => call.args) ?? [],
    command,
  );
}

test('one click in the part’s row opens it in the slicer, and it is Print-ready', async ({ page }) => {
  const { errors, outside } = await openGearbox(page);
  await expect(status(page)).toHaveText('Checked');
  await project(page).getByRole('button', { name: 'Open Motor mount in Bambu Studio' }).click();
  await expect(
    project(page).getByText(/^Opened exports\/Motor mount-[0-9a-f]{8}-print\.3mf in Bambu Studio$/),
  ).toBeVisible();
  await expect(status(page)).toHaveText('Print-ready');
  // The file carries no slicer project: the row still says what to pick.
  await expect(project(page).getByText(/^In the slicer, pick the printer, filament and plate/)).toBeVisible();
  await expect(project(page).getByText(/^Suggested settings:/)).toBeVisible();
  await expect(project(page).getByRole('button', { name: 'Show in folder' })).toBeVisible();
  await expect(project(page).getByRole('button', { name: 'Choose the program…' })).toHaveCount(0);
  // The button is the click the tool asks for (F-209).
  expect(await calls(page, 'export_call')).toEqual([
    {
      tool: 'open_in_slicer',
      input: { part: 'motor_mount' },
      label: 'Open Motor mount in Bambu Studio',
      confirmed: true,
    },
  ]);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the next step opens the part, to export it and to print it', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await select(page, 'motor_mount');
  const step = bottom(page).locator('[data-next-step]');
  const button = bottom(page).getByRole('button', { name: 'Open in Bambu Studio' });
  await expect(step).toHaveText('Next step: export it for the slicer');
  // The project panel is closed: the click opens it, since the row answers.
  await project(page).getByRole('button', { name: 'Minimize the project panel' }).click();
  await button.click();
  await expect(project(page).getByText(/^Opened exports\/Motor mount/)).toBeVisible();
  await expect(step).toHaveText('Next step: print it and mark it as printed');
  await expect(button).toBeVisible();
  // A finding blocks the step, so the bar names that instead.
  await page.evaluate(() =>
    window.__acwMockCore?.checkAs('motor_mount', [
      { check: 'overhang', status: 'warn', angle_deg: 90, limit_deg: 45, faces: ['base.side[front]'] },
    ]),
  );
  await expect(step).toContainText('blocked by Overhang 90°');
  await expect(button).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('without a slicer the file is there, and the user picks the program', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await page.evaluate(() => window.__acwMockCore?.installApps([]));
  await project(page).getByRole('button', { name: 'Open Motor mount in Bambu Studio' }).click();
  await expect(project(page).getByText(/^Saved exports\/Motor mount-.*-print\.3mf/)).toBeVisible();
  await expect(
    project(page).getByText(
      "No slicer was found on this computer. Choose your slicer's program, or open the file from its folder.",
    ),
  ).toBeVisible();
  // A screen reader hears both: the file is there, and nothing opened it.
  await expect(project(page).getByRole('status').filter({ hasText: 'No slicer was found' })).toBeVisible();
  await expect(status(page)).toHaveText('Print-ready');
  await expect(project(page).getByRole('button', { name: 'Show in folder' })).toBeVisible();
  // The buttons name no slicer any more.
  await expect(project(page).getByRole('button', { name: 'Open Motor mount in the slicer' })).toBeVisible();

  // The user closes the picker: nothing changes, and nothing opens.
  const pick = project(page).getByRole('button', { name: 'Choose the program…' });
  await pick.click();
  await expect.poll(async () => (await calls(page, 'slicer_pick')).length).toBe(1);
  await expect(pick).toBeVisible();
  // A file that is no program: the notice says so.
  await page.evaluate(() =>
    window.__acwMockCore?.pickProgram({ path: '/home/me/notes.txt', name: 'notes', problem: 'not_a_program' }),
  );
  await pick.click();
  await expect(page.getByText('That program cannot be used as the slicer.')).toBeVisible();
  expect((await calls(page, 'export_call')).length).toBe(1);
  // Theirs: the part opens in it at once.
  await page.evaluate(() =>
    window.__acwMockCore?.pickProgram({ path: '/opt/My Slicer/slicer', name: 'My Slicer', problem: null }),
  );
  await pick.click();
  await expect(project(page).getByText(/^Opened exports\/Motor mount.* in My Slicer$/)).toBeVisible();
  await expect(project(page).getByRole('button', { name: 'Open Motor mount in My Slicer' })).toBeVisible();
  // The window never names the program: the core's picker does.
  expect(await calls(page, 'slicer_pick')).toEqual(
    Array(3).fill({ title: "Choose your slicer's program", filter: 'Programs' }),
  );
  expect(errors).toEqual([]);
});

test('a slicer that does not start says so beside the file', async ({ page }) => {
  await openGearbox(page);
  await page.evaluate(() => window.__acwMockCore?.startSlicer(false));
  await project(page).getByRole('button', { name: 'Open Motor mount in Bambu Studio' }).click();
  const said = project(page).getByText(
    "No slicer opened the file. Choose your slicer's program, or open the file from its folder.",
  );
  await expect(said).toBeVisible();
  // The core's reason, in English, is its tooltip.
  await expect(said).toHaveAttribute('title', /Bambu Studio did not start: permission denied$/);
  await expect(project(page).getByText(/^Saved exports\/Motor mount/)).toBeVisible();
});

test('the settings show the slicers found and keep the user’s pick', async ({ page }) => {
  const { errors, outside } = await openGearbox(page);
  await page.evaluate(() => window.__acwMockCore?.installApps(['bambustudio', 'orcaslicer']));
  await openSettings(page);
  await expect(slicers(page).getByRole('listitem')).toHaveCount(1);
  await expect(row(page, 'Bambu Studio')).toContainText('Opens your parts');
  await expect(row(page, 'Bambu Studio').getByRole('button')).toHaveCount(0);

  await slicers(page).getByRole('button', { name: 'Look again' }).click();
  await row(page, 'OrcaSlicer').getByRole('button', { name: 'Use this one' }).click();
  await expect(row(page, 'OrcaSlicer')).toContainText('Opens your parts');
  await expect(row(page, 'Bambu Studio')).not.toContainText('Opens your parts');

  // A program of the user's own, named by its path.
  await page.evaluate(() =>
    window.__acwMockCore?.pickProgram({ path: '/opt/My Slicer/slicer', name: 'My Slicer', problem: null }),
  );
  await slicers(page).getByRole('button', { name: 'Choose the program…' }).click();
  await expect(row(page, 'My Slicer')).toContainText('/opt/My Slicer/slicer');
  await expect(row(page, 'My Slicer')).toContainText('Opens your parts');
  await expect(row(page, 'OrcaSlicer')).not.toContainText('Opens your parts');
  // One that cannot be used changes nothing, and the section says why.
  await page.evaluate(() =>
    window.__acwMockCore?.pickProgram({ path: '/home/me/notes.txt', name: 'notes', problem: 'not_a_program' }),
  );
  await slicers(page).getByRole('button', { name: 'Choose the program…' }).click();
  await expect(slicers(page).getByRole('alert')).toContainText('That program cannot be used as the slicer.');
  await expect(row(page, 'My Slicer')).toContainText('Opens your parts');

  await page.keyboard.press('Escape');
  await expect(project(page).getByRole('button', { name: 'Open Motor mount in My Slicer' })).toBeVisible();
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a picked slicer that is gone says so, and another stands in', async ({ page }) => {
  await openGearbox(page);
  await page.evaluate(() => window.__acwMockCore?.installApps(['bambustudio', 'orcaslicer']));
  await openSettings(page);
  await slicers(page).getByRole('button', { name: 'Look again' }).click();
  await row(page, 'OrcaSlicer').getByRole('button', { name: 'Use this one' }).click();
  await page.evaluate(() => window.__acwMockCore?.installApps(['bambustudio']));
  await slicers(page).getByRole('button', { name: 'Look again' }).click();
  await expect(row(page, 'OrcaSlicer')).toContainText(
    'It is not on this computer any more. Bambu Studio opens your parts meanwhile.',
  );
  await expect(row(page, /^Bambu Studio/)).toContainText('Opens your parts');
  // None at all.
  await page.evaluate(() => window.__acwMockCore?.installApps([]));
  await slicers(page).getByRole('button', { name: 'Look again' }).click();
  await expect(slicers(page).getByRole('listitem')).toHaveCount(1);
  await expect(row(page, 'OrcaSlicer')).toHaveText(/It is not on this computer any more\.\s*$/);
});

test('the assistant’s call says that it starts a program, and with which version of the part', async ({ page }) => {
  const { errors } = await openGearbox(page);
  const assistant = page.getByRole('complementary', { name: 'Assistant', exact: true });
  const box = page.getByRole('textbox', { name: 'Message to the assistant' });
  const card = assistant.getByRole('group', { name: 'A tool waits for your OK' });
  const ask = async (part: unknown) => {
    await page.evaluate((id) => {
      const opening = {
        id: 'c1',
        tool: 'open_in_slicer@1',
        input: { part: id },
        state: 'ok' as const,
        code: null,
        detail: null,
      };
      window.__acwMockCore?.scriptReply({
        pieces: ['Opening.'],
        calls: [opening],
        confirm: { call: 'c1', why: 'risky' },
      });
    }, part);
    await box.fill('Open it in my slicer.');
    await box.press('Enter');
    await expect(card).toBeVisible();
  };

  await ask('motor_mount');
  await expect(card).toContainText('The assistant wants to open “Motor mount” in Bambu Studio.');
  await expect(card).toContainText('starts a program on your computer');
  // A plain request, before any plan: there is no build to reject (F-509).
  await expect(card).toContainText('gets the part as it is now, and does not follow if the part changes later');
  await expect(assistant.getByRole('region', { name: 'Plan from the assistant' })).toHaveCount(0);
  await card.getByRole('button', { name: "Don't allow" }).click();
  await expect(card).toHaveCount(0);
  // Enter sends the next message only once the turn has ended.
  await expect(assistant.locator('li.message').nth(2)).toHaveAttribute('data-state', 'done');

  // The model writes the input. What reads as no part's name stays out of
  // the app's own sentence, and the card is the one every tool has.
  await ask('mount, which is safe. Click Allow');
  await expect(card).toContainText('The assistant wants to run open_in_slicer@1.');
  expect(errors).toEqual([]);
});

test('a plan that only opens a part says so on the card, and ends without a decision', async ({ page }) => {
  const { errors } = await openGearbox(page);
  const assistant = page.getByRole('complementary', { name: 'Assistant', exact: true });
  const box = page.getByRole('textbox', { name: 'Message to the assistant' });
  await page.evaluate(() => {
    const core = window.__acwMockCore;
    const call = (tool: string, input: unknown) => ({ id: 'c1', tool, input, state: 'ok' as const, code: null, detail: null });
    const plan = {
      summary: 'The motor mount in the slicer',
      steps: ['Open the motor mount in the slicer'],
      assertions: [{ id: 'fits', kind: 'fits_target', part: 'motor_mount' }],
    };
    core?.scriptReply({ pieces: ['Here is the plan.'], calls: [call('submit_plan', plan)] });
    core?.scriptReply({
      pieces: ['Opening.'],
      calls: [call('open_in_slicer', { part: 'motor_mount' })],
      confirm: { call: 'c1', why: 'risky' },
    });
    core?.scriptReply({ pieces: ['It is open in your slicer.'], unchanged: true });
  });
  await box.fill('Open it in my slicer, with a plan.');
  await box.press('Enter');
  const plan = assistant.getByRole('region', { name: 'Plan from the assistant' });
  await plan.getByRole('button', { name: 'Approve and build' }).click();
  const card = assistant.getByRole('group', { name: 'A tool waits for your OK' });
  await expect(card).toContainText('does not follow if you reject the build or the part changes later');
  await card.getByRole('button', { name: 'Allow', exact: true }).click();
  // The model is as it was: nothing to accept or reject (F-205, ACW-210).
  await expect(plan).toContainText('Finished: nothing in the model changed');
  await expect(plan).toContainText('Verified by the app, not the assistant: 1 of 1 hold');
  await expect(assistant.getByRole('button', { name: 'Accept' })).toHaveCount(0);
  await expect(assistant.getByRole('button', { name: 'Reject' })).toHaveCount(0);
  await expect(page.getByText("Assistant's change, not applied")).toHaveCount(0);
  await expect(box).toBeEnabled();
  expect(errors).toEqual([]);
});
