import { expect, test, type Page } from '@playwright/test';
import type { MockReply } from '../src/lib/core/mock';
import { frames, open } from './app';

// A check of the assistant's own plan can be wrong while the part is right
// (F-204, AD-18). The card of the waiting build shows the old check, the new
// one, the app's number for each and the reason. Only the user's yes corrects
// it; without it the check stays failed.

const assistant = (page: Page) => page.getByRole('complementary', { name: /^(Assistant|Assistent)$/ });
const box = (page: Page) => assistant(page).getByRole('textbox', { name: 'Message to the assistant' });
const card = (page: Page) => assistant(page).getByRole('region', { name: /^(Plan from the assistant|Plan des Assistenten)$/ }).last();
const corrections = (page: Page) => card(page).getByTestId('plan-correction');
const checks = (page: Page) => card(page).getByRole('list', { name: /^(Done when|Fertig, wenn)$/ }).getByRole('listitem');

const call = (tool: string, input: unknown) => ({ id: tool, tool, input, state: 'ok' as const, code: null, detail: null });
const sent = (page: Page) =>
  page.evaluate(() => window.__acwMockCore?.calls.filter((c) => c.command === 'chat_correct').map((c) => c.args) ?? []);

const LENGTH = { id: 'length_x', kind: 'size' as const, part: 'motor_mount', axis: 'X' as const, min_mm: 74.9, max_mm: 75.1 };
const GAP = { id: 'no_gap', kind: 'clearance' as const, part: 'motor_mount', ref: 'body.start', to: 'wall.end', min_mm: 0, max_mm: 0.05 };
const INSET = { id: 'inset', kind: 'clearance' as const, part: 'motor_mount', ref: 'motor_holes[h1].wall', to: 'body.side[north]', min_mm: 3.4, max_mm: 3.6 };
const THICK = { id: 'thick', kind: 'size' as const, part: 'motor_mount', axis: 'Z' as const, min_mm: 4.9, max_mm: 5.1 };

const failed = (id: string, measured_mm: number | null, detail: string) => ({ id, status: 'failed' as const, measured_mm, detail });
const passed = (id: string, measured_mm: number) => ({ id, status: 'passed' as const, measured_mm, detail: null });

/** The three wrong checks of ACW-206 and what the assistant would have instead. */
const ALL: MockReply = {
  pieces: ['The mount is built. Three checks of my plan were wrong: please look at them.'],
  verdict: {
    checks: [
      failed('length_x', 81, 'its extent along X is 81 mm; the plan wants 74.9 to 75.1 mm'),
      failed('inset', 3.1, 'the distance is 3.1 mm; the plan wants 3.4 to 3.6 mm'),
      failed('no_gap', null, 'motor_mount has no face wall.end, but bulkhead has'),
      passed('thick', 5),
    ],
  },
  corrections: [
    {
      planned: LENGTH,
      corrected: { ...LENGTH, min_mm: 80.9, max_mm: 81.1 },
      now: passed('length_x', 81),
      reason: 'I left out the round ends of the arms: 4.5 + 70 + 6.5 mm is 81 mm.',
    },
    {
      planned: INSET,
      corrected: { ...INSET, kind: 'axis_distance', min_mm: 4.95, max_mm: 5.05 },
      now: passed('inset', 5.0000001),
      reason: 'The app decides how wide the screw hole is, so I measure to its middle.',
    },
    {
      planned: GAP,
      corrected: { ...GAP, to_part: 'bulkhead' },
      now: passed('no_gap', 0),
      reason: 'wall.end is a face of the bulkhead, not of the mount.',
    },
  ],
};

/** Opens a project and has the assistant build a plan with `replies` after its first edit. */
async function build(page: Page, assertions: unknown[], replies: MockReply[]) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await page
    .getByRole('complementary', { name: 'Project', exact: true })
    .getByRole('button', { name: 'Open project…' })
    .click();
  await expect(page.getByRole('banner')).toContainText('gearbox');
  await page.evaluate((scripts) => {
    for (const script of scripts) window.__acwMockCore?.scriptReply(script);
  }, [
    { pieces: ['Here is my plan.'], calls: [call('submit_plan', { summary: 'A longer mount', steps: ['Make the base 5 mm thick'], assertions })] },
    { pieces: ['Building.'], calls: [call('set_parameter', { name: 'base_t', value: '5 mm' })] },
    ...replies,
  ] satisfies MockReply[]);
  await box(page).fill('A longer mount, please.');
  await box(page).press('Enter');
  await card(page).getByRole('button', { name: 'Approve and build' }).click();
  await expect(card(page)).toContainText('Waits for your decision');
  return opened;
}

test('a wrong check waits for the user with both checks, both numbers and the reason (F-204, AD-18)', async ({ page }) => {
  const { errors, outside } = await build(page, [LENGTH, INSET, GAP, THICK], [ALL]);
  // It cost no further round, and nothing counts as held before a yes.
  await expect(card(page)).toContainText('Verified by the app, not the assistant: 1 of 4 hold');
  await expect(card(page)).not.toContainText('The app checked the build');
  await expect(corrections(page)).toHaveCount(3);

  const [length, inset, gap] = [0, 1, 2].map((n) => corrections(page).nth(n));
  await expect(length!).toContainText('The assistant says the check is wrong, not the part');
  await expect(length!.locator('dd')).toHaveText([
    /^Motor mount: size along X, 74.9 to 75.1 mm\s*✗\s*Fails: the app measured 81 mm$/,
    /^Motor mount: size along X, 80.9 to 81.1 mm\s*✓\s*Holds: the app measured 81 mm$/,
    'I left out the round ends of the arms: 4.5 + 70 + 6.5 mm is 81 mm.',
  ]);
  await expect(card(page).getByText('Without your yes a check stays failed')).toHaveCount(1);
  // Each block and each button says in words which check it is about.
  await expect(corrections(page).nth(0)).toHaveAccessibleName(/^The assistant says .*: Motor mount: size along X, 74.9 to 75.1 mm$/);
  await expect(length!.getByRole('button', { name: 'Yes, correct the check' })).toHaveAttribute(
    'title',
    'Instead of “Motor mount: size along X, 74.9 to 75.1 mm” the check is “Motor mount: size along X, 80.9 to 81.1 mm”. Nothing of the model changes.',
  );
  // The palette has the decision on the change, but no yes to a check whose numbers are out of sight.
  await page.keyboard.press('Control+k');
  const palette = page.getByRole('dialog');
  await expect(palette.locator('[data-action-id="chat.accept"]')).toHaveCount(1);
  await expect(palette.locator('[data-action-id^="chat.correctCheck"]')).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(inset!.locator('dd').nth(1)).toHaveText(
    /^Motor mount: from the middle of motor_holes\[h1\].wall to body.side\[north\], 4.95 to 5.05 mm\s*✓\s*Holds: the app measured 5 mm$/,
  );
  await expect(gap!.locator('dd')).toHaveText([
    /✗\s*Fails: motor_mount has no face wall.end, but bulkhead has$/,
    /^Motor mount: from body.start to wall.end of Bulkhead, 0 to 0.05 mm\s*✓\s*Holds: the app measured 0 mm$/,
    'wall.end is a face of the bulkhead, not of the mount.',
  ]);

  // Yes to one: it alone holds, and the list shows it as it counts now.
  await length!.getByRole('button', { name: 'Yes, correct the check' }).click();
  await expect(card(page)).toContainText('2 of 4 hold');
  await expect(checks(page).first()).toHaveText(/Holds\s*Motor mount: size along X, 80.9 to 81.1 mm/);
  await expect(length!).toContainText('You corrected this check.');
  // The old check and its number stay in sight.
  await expect(length!.locator('dd').first()).toContainText('74.9 to 75.1 mm');
  await expect(checks(page).nth(1)).toHaveText(/Fails\s*Motor mount: from motor_holes/);

  // And the way back.
  await length!.getByRole('button', { name: 'Take it back' }).click();
  await expect(card(page)).toContainText('1 of 4 hold');
  await expect(checks(page).first()).toHaveText(/Fails\s*Motor mount: size along X, 74.9 to 75.1 mm/);

  for (const n of [0, 1, 2]) await corrections(page).nth(n).getByRole('button', { name: 'Yes, correct the check' }).click();
  await expect(card(page)).toContainText('4 of 4 hold');
  await expect(corrections(page).getByRole('button', { name: 'Take it back' })).toHaveCount(3);
  const plan = 2;
  expect(await sent(page)).toEqual([
    { plan, check: 'length_x', yes: true },
    { plan, check: 'length_x', yes: false },
    { plan, check: 'length_x', yes: true },
    { plan, check: 'inset', yes: true },
    { plan, check: 'no_gap', yes: true },
  ]);

  // The decision on the change is another one, and ends this one.
  await card(page).getByRole('button', { name: 'Accept' }).click();
  await expect(card(page)).toContainText('Accepted');
  await expect(corrections(page)).toHaveCount(3);
  await expect(corrections(page).getByRole('button')).toHaveCount(0);
  await expect(corrections(page).first()).toContainText('You corrected this check.');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a click on a card leaves it where it is, also once the change is accepted (F-200, F-204)', async ({ page }) => {
  await build(page, [LENGTH, INSET, GAP, THICK], [ALL]);
  const list = assistant(page).getByRole('list', { name: 'Conversation' });
  const first = corrections(page).first();
  const answer = first.getByRole('button');
  // The card is longer than the panel: the user scrolls to its first check.
  await list.evaluate((el) => new Promise((done) => {
    el.addEventListener('scroll', () => requestAnimationFrame(done), { once: true });
    const check = el.querySelector('[data-testid="plan-correction"]')!;
    el.scrollBy({ top: check.getBoundingClientRect().top - el.getBoundingClientRect().top - 40 });
  }));
  const place = () => answer.evaluate((el) => el.getBoundingClientRect().top);
  const before = await place();
  expect(await list.evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight)).toBeGreaterThan(200);

  await answer.click();
  await expect(answer).toHaveText('Take it back');
  await frames(page);
  // The text above it changes, so it may move by a line or two.
  expect(Math.abs((await place()) - before)).toBeLessThan(60);
  await expect(first).toBeInViewport({ ratio: 1 });

  await answer.click();
  await expect(answer).toHaveText('Yes, correct the check');
  await frames(page);
  expect(Math.abs((await place()) - before)).toBeLessThan(60);

  // Accept has nothing to show at the end: no reply comes of it.
  await assistant(page).getByRole('group', { name: 'The assistant\'s change' }).getByRole('button', { name: 'Accept' }).click();
  await expect(first).toContainText('Not corrected: the check stays failed.');
  await frames(page);
  await expect(first).toBeInViewport({ ratio: 1 });
});

test('without the user\'s yes the check stays failed, also once the change is accepted (F-204, AD-18)', async ({ page }) => {
  await build(page, [LENGTH, INSET, GAP, THICK], [ALL]);
  await card(page).getByRole('button', { name: 'Accept' }).click();
  await expect(card(page)).toContainText('Accepted');
  await expect(card(page)).toContainText('1 of 4 hold');
  await expect(corrections(page).first()).toContainText('Not corrected: the check stays failed.');
  await expect(checks(page).first()).toHaveText(/Fails\s*Motor mount: size along X, 74.9 to 75.1 mm/);
});

test('a check whose part is wrong too goes back to the assistant, and a build without corrections has no question', async ({ page }) => {
  // The first round: a wrong check, and a part that is too thin as well.
  const both = structuredClone(ALL);
  both.verdict!.checks[3] = failed('thick', 4, 'its extent along Z is 4 mm; the plan wants 4.9 to 5.1 mm');
  await build(page, [LENGTH, INSET, GAP, THICK], [
    both,
    { pieces: ['Fixing.'], calls: [call('set_parameter', { name: 'base_t', value: '5 mm' })] },
    { pieces: ['Fixed.'] },
  ]);
  await expect(card(page)).toContainText('The app checked the build 2 times.');
  await expect(card(page)).toContainText('4 of 4 hold');
  await expect(corrections(page)).toHaveCount(0);
});

test('the correction reads in German, and the keyboard reaches its button (NF-19, NF-20)', async ({ page }) => {
  await build(page, [LENGTH, INSET, GAP, THICK], [ALL]);
  await page.getByRole('button', { name: 'Settings' }).click();
  const settings = page.getByRole('dialog', { name: 'Settings' });
  await settings.getByRole('button', { name: 'Deutsch' }).click();
  await page.keyboard.press('Escape');
  const inset = corrections(page).nth(1);
  await expect(inset).toContainText('Der Assistent sagt: Die Prüfung ist falsch, nicht das Teil');
  await expect(inset.locator('dt')).toHaveText(['Alte Prüfung', 'Neue Prüfung', 'Grund']);
  await expect(inset.locator('dd').nth(1)).toHaveText(
    /^Motor mount: von der Mitte von motor_holes\[h1\].wall bis body.side\[north\], 4.95 bis 5.05 mm\s*✓\s*Erfüllt: Die App hat 5 mm gemessen$/,
  );
  const yes = inset.getByRole('button', { name: 'Ja, Prüfung korrigieren' });
  await yes.focus();
  await page.keyboard.press('Enter');
  await expect(inset).toContainText('Sie haben diese Prüfung korrigiert.');
  await expect(inset.getByRole('button', { name: 'Zurücknehmen' })).toBeVisible();
});
