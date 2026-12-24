import { expect, test, type Locator, type Page } from '@playwright/test';
import { historyRows, open, said, steps, undone } from './app';

// The History tab (F-213, AC-05): every change, print and export of the
// project in the order they happened, also those of earlier sessions. The
// mocked core keeps the timeline as the core does; crates/acw-tools/tests/
// timeline.rs reads it from real action logs.

test.use({ timezoneId: 'UTC' });

const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const selection = (page: Page) => page.getByRole('region', { name: 'Selection' }).getByRole('listitem');
const bottom = (page: Page) => page.getByRole('region', { name: 'Checks and history' });
const partFilter = (page: Page) => bottom(page).getByRole('combobox', { name: 'Part' });
const whoFilter = (page: Page) => bottom(page).getByRole('combobox', { name: 'Who made it' });
/** The day a row shows, which only the first row of each day does. */
const day = (row: Locator) => row.locator('.day:not(.same)');

async function openHistory(page: Page, name: string) {
  // Two days after the last entry of the projects that have a past.
  await page.clock.setFixedTime('2026-12-22T12:00:00Z');
  const opened = await open(page);
  await openProject(page, name);
  await page.getByRole('tab', { name: 'History' }).click();
  return opened;
}

async function openProject(page: Page, name: string) {
  await page.evaluate((folder) => window.__acwMockCore!.invoke('project_open', { folder }), `/projects/${name}`);
  await expect(page.getByRole('banner')).toContainText(name);
}

/** The arguments of each `command` the window sent. */
const sent = (page: Page, command: string) =>
  page.evaluate((name) => window.__acwMockCore!.calls.filter((c) => c.command === name).map((c) => c.args), command);

test('the whole life of the project shows, newest first, and a failed print, its edit and the reprint read in order', async ({ page }) => {
  const { errors, outside } = await openHistory(page, 'reprint');
  // The panel's edge gives the list more room.
  await page.getByRole('separator', { name: 'Resize checks and history' }).focus();
  for (let i = 0; i < 4; i += 1) await page.keyboard.press('Shift+ArrowUp');

  await expect(steps(page)).toHaveText([
    'Set wall_t = 2 mm',
    'Delete Cover',
    'Printed',
    'Opened in Bambu Studio',
    'Assistant: A wider base so the corners hold',
    'Set radius of Motor mount · Corners to 5 mm',
    'Print failed',
    'Exported for the slicer',
    'Set hole_n = 6',
    'Assistant: Spur gear with a hub, and a cover',
    'Assistant: Motor mount for the gearbox',
  ]);
  const rows = historyRows(page);
  await expect(rows.nth(2)).toContainText('4:10 PM');
  await expect(rows.nth(2)).toContainText('Sits flat, the motor fits');
  await expect(rows.nth(2)).toContainText('Motor mount');
  await expect(rows.nth(2)).toContainText('You');
  await expect(rows.nth(3)).toContainText('Motor mount-9ab4e017-print.3mf');
  await expect(rows.nth(4)).toContainText('Assistant');
  await expect(rows.nth(6)).toContainText('The corners lifted from the plate');
  await expect(rows.nth(9)).toContainText('Spur gear, Cover');
  // A step the model does not hold says so, and since when or why.
  await expect(undone(page)).toHaveText(['Set radius of Motor mount · Corners to 5 mm']);
  await expect(rows.nth(5).getByText('undone')).toHaveAttribute('title', /^Undone: Saturday/);
  await expect(rows.nth(0).getByText('not kept')).toHaveAttribute('title', /before this was saved/);
  // Each day is named once.
  await expect(day(rows.nth(0))).toHaveText('Yesterday');
  await expect(day(rows.nth(1))).toHaveCount(0);
  await expect(day(rows.nth(2))).toHaveText('Dec 19');
  await expect(day(rows.nth(8))).toHaveText('Dec 18');
  // Undo reaches nothing of an earlier session, so no row offers it.
  await expect(rows.getByRole('button', { name: /Go back|again/ })).toHaveCount(0);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('the list is there again after a restart, with the changes, prints and exports of this session', async ({ page }) => {
  await openHistory(page, 'workshop');
  await expect(page.getByText('No history yet.')).toBeVisible();
  await expect(partFilter(page)).toHaveCount(0);

  const edit = (tool: string, input: unknown, label: string) =>
    page.evaluate(
      ([name, args, words]) => {
        const core = window.__acwMockCore!;
        return core.invoke('project_snapshot').then(({ slices }) =>
          core.invoke('edit_call', { tool: name as string, input: args, label: words as string, based_on: slices.project!.revision }),
        );
      },
      [tool, input, label] as const,
    );
  await edit('record_print', { part: 'motor_mount', result: 'failed', note: 'It bent' }, 'Mark Motor mount as printed');
  await edit('set_parameter', { name: 'base_t', value: '6 mm' }, 'Set base_t = 6 mm');
  await edit('record_print', { part: 'motor_mount', result: 'ok' }, 'Mark Motor mount as printed');
  await page.evaluate(() =>
    window.__acwMockCore!.invoke('export_call', { tool: 'export', input: { part: 'spur_gear', format: 'step' }, label: 'Export' }),
  );
  const told = ['Exported as STEP', 'Printed', 'Set base_t = 6 mm', 'Print failed'];
  await expect(steps(page)).toHaveText(told);
  await expect(historyRows(page).nth(3)).toContainText('It bent');
  await expect(historyRows(page).first()).toContainText('Spur gear');
  // An export is no step: undo goes on with the print.
  await expect(historyRows(page).nth(1)).toHaveAttribute('aria-current', 'step');

  await openProject(page, 'axle');
  await expect(page.getByText('No history yet.')).toBeVisible();
  await openProject(page, 'workshop');
  await expect(steps(page)).toHaveText(told);
  await expect(historyRows(page).getByRole('button', { name: /Go back/ })).toHaveCount(0);
});

test('a filter keeps the entries of one part, or those of the user or the assistant', async ({ page }) => {
  const { errors } = await openHistory(page, 'reprint');
  await expect(partFilter(page).getByRole('option')).toHaveText(['All parts', 'Motor mount', 'Spur gear', 'Cover (deleted)']);
  await expect(whoFilter(page).getByRole('option')).toHaveText(['Everyone', 'You', 'Assistant']);

  await partFilter(page).selectOption('Spur gear');
  await expect(steps(page)).toHaveText(['Set hole_n = 6', 'Assistant: Spur gear with a hub, and a cover']);
  await whoFilter(page).selectOption('Assistant');
  await expect(steps(page)).toHaveText(['Assistant: Spur gear with a hub, and a cover']);
  await partFilter(page).selectOption('Cover (deleted)');
  await whoFilter(page).selectOption('You');
  await expect(steps(page)).toHaveText(['Delete Cover']);
  await partFilter(page).selectOption('All parts');
  await expect(steps(page).first()).toHaveText('Set wall_t = 2 mm');
  await expect(historyRows(page).filter({ hasText: 'Assistant:' })).toHaveCount(0);

  // The other tab has no filter, and this one still has its own.
  await page.getByRole('tab', { name: 'Checks' }).click();
  await expect(whoFilter(page)).toHaveCount(0);
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(whoFilter(page)).toHaveValue('user');
  // Another project starts with everything.
  await openProject(page, 'gearbox');
  await expect(steps(page)).toHaveText(['Set plate_h', 'Set base_t']);
  await whoFilter(page).selectOption('Assistant');
  await expect(bottom(page)).toContainText('Nothing here matches the filter.');
  await bottom(page).getByRole('button', { name: 'Show everything' }).click();
  await expect(steps(page)).toHaveCount(2);
  await expect(whoFilter(page)).toHaveValue('all');
  expect(errors).toEqual([]);
});

test('a click on an entry selects what it changed, with the view on the part', async ({ page }) => {
  const { errors } = await openHistory(page, 'reprint');
  const canvas = page.locator('canvas');
  await page.evaluate(() => window.__acwMockCore!.invoke('selection_set', { target: { part: { part: 'spur_gear' } }, add: false }));
  await expect(selection(page)).toHaveText(['Spur gear (the whole part)']);
  await project(page).getByRole('button', { name: 'Hide Motor mount' }).click();
  const before = await canvas.getAttribute('data-camera');

  await steps(page).filter({ hasText: 'A wider base' }).click();
  // The mock draws a face of the base, and none of the rounding.
  await expect(selection(page)).toHaveText(['Motor mount: Base']);
  // A hidden part shows again, and the view turns to it.
  await expect(project(page).getByRole('button', { name: 'Hide Motor mount' })).toBeVisible();
  if (before !== null) await expect(canvas).not.toHaveAttribute('data-camera', before);
  expect(await sent(page, 'selection_set')).toContainEqual({
    target: { changed: [{ part: 'motor_mount', features: ['base', 'corners'] }] },
    add: false,
  });
  // A print is about the whole part.
  await steps(page).filter({ hasText: 'Printed' }).click();
  await expect(selection(page)).toHaveText(['Motor mount (the whole part)']);

  // A part that is gone leaves the selection, without an error.
  await steps(page).filter({ hasText: 'Delete Cover' }).click();
  await expect(selection(page)).toHaveText(['Motor mount (the whole part)']);
  await expect(page.getByRole('alert')).toHaveCount(0);
  // A parameter no part uses is in the project tree.
  await steps(page).filter({ hasText: 'Set wall_t' }).click();
  await expect(project(page).locator('[data-parameter="wall_t"] [data-action]').first()).toBeFocused();
  expect(errors).toEqual([]);
});

test('a click goes back to before a step, and forward to an undone one (F-205)', async ({ page }) => {
  await openHistory(page, 'gearbox');
  const base = project(page).getByRole('textbox', { name: 'Expression of base_t' });
  for (const value of ['5 mm', '6 mm', '7 mm']) {
    await base.fill(value);
    await base.press('Enter');
    await expect(steps(page).first()).toHaveText(`Set base_t = ${value}`);
  }
  const rows = historyRows(page);
  await expect(rows.getByRole('button', { name: /^Go back to before/ })).toHaveCount(5);
  await rows.getByRole('button', { name: 'Go back to before “Set base_t = 6 mm”' }).click();
  await expect(undone(page)).toHaveText(['Set base_t = 7 mm', 'Set base_t = 6 mm']);
  await expect(base).toHaveValue('5 mm');
  await expect(rows.nth(2)).toHaveAttribute('aria-current', 'step');
  // It was one command, on the model the window showed.
  expect(await sent(page, 'edit_undo')).toEqual([{ based_on: 3, to: expect.any(Number) }]);

  await rows.getByRole('button', { name: 'Make “Set base_t = 6 mm” again' }).click();
  await expect(undone(page)).toHaveText(['Set base_t = 7 mm']);
  await expect(base).toHaveValue('6 mm');
  // A new step takes the undone one's place: redo does not reach it any more, and it stays in the list.
  await base.fill('8 mm');
  await base.press('Enter');
  await expect(steps(page).first()).toHaveText('Set base_t = 8 mm');
  await expect(undone(page)).toHaveText(['Set base_t = 7 mm']);
  await expect(rows.getByRole('button', { name: /again$/ })).toHaveCount(0);
  await expect(page.getByRole('alert')).toHaveCount(0);
});

test("a click on the assistant's build opens the conversation it came from (D-11)", async ({ page }) => {
  await openHistory(page, 'gearbox');
  const call = (tool: string, input: unknown) => ({ id: 'call-1', tool, input, state: 'ok' as const, code: null, detail: null });
  const plan = {
    summary: 'A thicker base plate',
    steps: ['Make the base 5 mm thick'],
    assertions: [{ id: 'thick', kind: 'size', part: 'motor_mount', axis: 'Z', min_mm: 4.9, max_mm: 5.1 }],
  };
  await page.evaluate(
    (replies) => replies.forEach((reply) => window.__acwMockCore?.scriptReply(reply)),
    [
      { pieces: ['Here is the plan.'], calls: [call('submit_plan', plan)] },
      { pieces: ['Building.'], calls: [call('set_parameter', { name: 'base_t', value: '5 mm' })] },
      { pieces: ['Built.'] },
    ],
  );
  const box = assistant(page).getByRole('textbox', { name: 'Message to the assistant' });
  await box.fill('Make the base thicker.');
  await box.press('Enter');
  await assistant(page).getByRole('button', { name: 'Approve and build' }).click();
  await assistant(page).getByRole('button', { name: 'Accept' }).first().click();
  const build = steps(page).filter({ hasText: 'Assistant: A thicker base plate' });
  await expect(build).toHaveAttribute('title', /Opens the conversation it came from/);

  await page.evaluate(() => window.__acwMockCore!.invoke('chat_new', { drop_unsaved: false }));
  await expect(assistant(page)).not.toContainText('Make the base thicker.');
  await page.getByRole('button', { name: 'Minimize the assistant' }).click();
  await expect(assistant(page)).toBeHidden();
  await build.click();
  await expect(assistant(page)).toContainText('Make the base thicker.');
  await expect(selection(page)).toHaveText(['Motor mount: Base']);
  // The keyboard stays in the list.
  await expect(build).toBeFocused();

  // One that cannot be opened now says why, and what the build changed is selected all the same.
  await page.evaluate(() => window.__acwMockCore!.invoke('chat_new', { drop_unsaved: false }));
  await box.fill('And the gear?');
  await box.press('Enter');
  // A running reply holds the conversation: the refusal is about the disk only once it is done.
  await expect(assistant(page).locator('[data-state]').last()).toHaveAttribute('data-state', 'done');
  await expect(assistant(page)).toContainText('And the gear?');
  await page.evaluate(() => window.__acwMockCore!.failChatSaves('The disk is full.'));
  await build.click();
  await expect(page.getByTestId('chat-leaving')).toBeVisible();
});

test('ten thousand entries scroll without a wait, and only those in sight are drawn (NF-05)', async ({ page }) => {
  const { errors } = await openHistory(page, 'long-life');
  const rows = historyRows(page);
  await expect(rows.first()).toHaveAttribute('aria-setsize', '10010');
  expect(await rows.count()).toBeLessThan(60);

  // Wherever the list is thrown to, the next picture already has its rows.
  const missing = await page.evaluate(async () => {
    const list = document.querySelector<HTMLElement>('ol[aria-label="Steps, newest first"]')!;
    const scroller = list.parentElement!;
    const frame = () => new Promise((resolve) => requestAnimationFrame(resolve));
    const height = list.firstElementChild!.getBoundingClientRect().height;
    let empty = 0;
    for (let i = 1; i <= 20; i += 1) {
      // The browser may say that it scrolled some frames late, while a graphics
      // card in software draws the project's picture. The rows are there before
      // the frame ends in which it does.
      const scrolled = new Promise((resolve) => scroller.addEventListener('scroll', resolve, { once: true }));
      scroller.scrollTop = (i * 7919 * height) % (scroller.scrollHeight - scroller.clientHeight);
      await scrolled;
      await frame();
      const at = scroller.getBoundingClientRect();
      const shown = document.elementFromPoint(at.left + at.width / 2, at.top + at.height / 2);
      if (!shown?.closest('li')) empty += 1;
    }
    return empty;
  });
  expect(missing).toBe(0);
  expect(await rows.count()).toBeLessThan(60);

  // The keyboard goes to the first and the last entry, and by steps.
  await rows.first().locator('.what').focus();
  await page.keyboard.press('End');
  await expect(rows.last()).toHaveAttribute('aria-posinset', '10010');
  await expect(said(rows.last())).toBeFocused();
  await page.keyboard.press('ArrowUp');
  await expect(page.locator('li[aria-posinset="10009"] .what')).toBeFocused();
  await page.keyboard.press('Home');
  await expect(page.locator('li[aria-posinset="1"] .what')).toBeFocused();
  await page.keyboard.press('PageDown');
  await expect(page.locator('li[aria-posinset="1"] .what')).not.toBeFocused();
  expect(errors).toEqual([]);
});

test('what is in sight stays there when a new entry comes on top', async ({ page }) => {
  await openHistory(page, 'long-life');
  const rows = historyRows(page);
  await expect(rows.first()).toHaveAttribute('aria-setsize', '10010');
  await page.evaluate(() => {
    document.querySelector('ol[aria-label="Steps, newest first"]')!.parentElement!.scrollTop = 26 * 500 + 7;
  });
  const row = page.locator('li[aria-posinset="502"]');
  await expect(row).toBeVisible();
  const id = await row.getAttribute('data-entry');
  const y = (await row.boundingBox())!.y;

  const base = project(page).getByRole('textbox', { name: 'Expression of base_t' });
  await base.fill('5 mm');
  await base.press('Enter');
  const same = page.locator(`li[data-entry="${id}"]`);
  await expect(same).toHaveAttribute('aria-posinset', '503');
  expect((await same.boundingBox())!.y).toBeCloseTo(y, 0);
});

test('another project starts at its newest entry, wherever the list of the one before was', async ({ page }) => {
  await openHistory(page, 'long-life');
  const rows = historyRows(page);
  const list = page.locator('ol[aria-label="Steps, newest first"]');
  await expect(rows.first()).toHaveAttribute('aria-setsize', '10010');
  // Down to an entry whose id the other project has too: the past of both counts from 0.
  await list.evaluate((ol) => (ol.parentElement!.scrollTop = 26 * 10_004));
  await page.locator('li[aria-posinset="10006"] .what').focus();

  await openProject(page, 'reprint');
  await expect(rows.first()).toHaveAttribute('aria-posinset', '1');
  await expect(rows.first()).not.toHaveAttribute('aria-setsize', '10010');
  expect(await list.evaluate((ol) => ol.parentElement!.scrollTop)).toBe(0);
  await expect(rows.first().locator('.what')).toHaveAttribute('tabindex', '0');
});

test('the list says when earlier sessions are still being read, and when a part of the log cannot be', async ({ page }) => {
  await page.clock.setFixedTime('2026-12-22T12:00:00Z');
  await open(page);
  await page.evaluate(() => {
    const w = window as unknown as { __goOn: () => void };
    w.__goOn = window.__acwMockCore!.holdHistory();
    window.__acwMockCore!.breakHistory(2);
  });
  await openProject(page, 'reprint');
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(bottom(page)).toContainText('Reading the history…');
  const base = project(page).getByRole('textbox', { name: 'Expression of base_t' });
  await base.fill('5 mm');
  await base.press('Enter');
  await expect(steps(page)).toHaveText(['Set base_t = 5 mm']);
  await expect(bottom(page)).toContainText('Still reading what happened before the project was opened…');
  await page.evaluate(() => (window as unknown as { __goOn: () => void }).__goOn());
  await expect(steps(page).nth(1)).toHaveText('Set wall_t = 2 mm');
  await expect(bottom(page)).not.toContainText('Still reading');
  await expect(bottom(page)).toContainText('2 entries of the log could not be read.');
});
