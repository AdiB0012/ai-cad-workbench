import { expect, test, type Page } from '@playwright/test';
import { makeEmpty, open } from './app';

// The first-run guide (spec section 7, "First run"; NF-18, AC-16): from the
// first start to a motor mount for the slicer on default fits, then the fit
// coupon's results in one click. The mocked model plays the assistant; the
// same flow with the real geometry worker is in the workflow layer
// (crates/acw-app/tests/workflow.rs).

const guide = (page: Page) => page.getByRole('region', { name: 'Getting started' });
const steps = (page: Page) => guide(page).getByRole('list', { name: 'Steps' }).getByRole('button');
const button = (page: Page, name: string | RegExp) => guide(page).getByRole('button', { name });
const box = (page: Page) => page.getByRole('textbox', { name: 'Message to the assistant' });
const assistant = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings' });

const PEG = ['no_fit', 'press', 'press', 'sliding', 'sliding', 'loose', 'loose', 'loose'];
const STEEL = ['no_fit', 'no_fit', 'sliding', 'sliding', 'loose', 'loose', 'loose', 'loose'];
const HOLES = ['0.00', '0.05', '0.10', '0.15', '0.20', '0.25', '0.30', '0.40'];

/** A tool call of the scripted model, as the core ran it. */
function call(tool: string, input: unknown) {
  return { id: `call-${tool}-${JSON.stringify(input).length}`, tool, input, state: 'ok' as const, code: null, detail: null };
}

const part = 'motor_mount';
const m3 = (id: string, points: [number, number][]) =>
  call('add_hole', {
    part,
    id,
    intent: 'M3 screws pass through',
    on: { face: 'plate.end' },
    kind: 'clearance',
    size: 'M3',
    depth_mm: 'through',
    at: points.map((at_mm, i) => ({ id: `s${i + 1}`, at_mm })),
  });

/** The assistant's side of the first part: the plan, the build, and Verify. */
const REPLIES = [
  {
    pieces: ['Here is the plan.'],
    calls: [
      call('submit_plan', {
        summary: 'A motor mount for a 28 mm motor',
        steps: ['A 50 x 40 mm plate, 4 mm thick', "The shaft's hole and the M3 screw holes"],
        assertions: [{ id: 'checks', kind: 'checks_pass', part }],
      }),
    ],
  },
  {
    pieces: ['Building.'],
    calls: [
      call('create_part', { part }),
      call('add_sketch', {
        part,
        id: 'outline',
        intent: "The plate's outline",
        on: { plane: 'XY' },
        entities: [{ id: 'r', rect: { centre_mm: [0, 0], length_mm: 50, width_mm: 40 } }],
      }),
      call('add_extrude', { part, id: 'plate', intent: 'The motor sits on it', profile: 'outline', distance_mm: 4, operation: 'new' }),
      m3('motor_screws', [[8, 0], [-8, 0], [0, 9.5], [0, -9.5]]),
      m3('corner_screws', [[20, 15], [-20, 15], [-20, -15], [20, -15]]),
    ],
  },
  {
    pieces: ['The mount is built.'],
    verdict: { checks: [{ id: 'checks', status: 'passed' as const, measured_mm: null, detail: null }] },
  },
];

/** The app's first start, without a model. */
async function firstStart(page: Page) {
  const watched = await open(page);
  await page.evaluate(() => {
    window.__acwMockCore?.connectModel(null);
    window.__acwMockCore?.firstStart(512);
  });
  await expect(guide(page)).toBeVisible();
  return watched;
}

function calls(page: Page, command: string): Promise<unknown[]> {
  return page.evaluate(
    (name) => window.__acwMockCore?.calls.filter((c) => c.command === name).map((c) => c.args) ?? [],
    command,
  );
}

test('the first start leads from the printer to a motor mount for the slicer and its measured fits (AC-16)', async ({
  page,
}) => {
  const { errors, outside } = await firstStart(page);
  await expect(steps(page)).toHaveText([/Printer/, /AI model/, /First part/, /Fit coupon/]);

  // 1. The printer: the P1P in place of the default. The step stays in view.
  await expect(guide(page).getByRole('heading', { name: 'Which printer do you use?' })).toBeVisible();
  await guide(page)
    .getByRole('listitem')
    .filter({ hasText: 'P1P' })
    .getByRole('button', { name: 'Use for new projects' })
    .click();
  await expect(steps(page).first()).toHaveAccessibleName('Printer done');
  await button(page, /^Continue with .*P1P$/).click();
  expect(await calls(page, 'printers_set_default')).toEqual([{ id: 'bambu-lab-p1p' }]);

  // 2. A model on this computer.
  await expect(guide(page).getByRole('heading', { name: 'Which AI model should build for you?' })).toBeVisible();
  await expect(button(page, 'Continue')).toBeDisabled();
  await button(page, 'Local model').click();
  await page.evaluate(() => window.__acwMockCore?.serveModels(['qwen3:8b', 'llama3.3']));
  await button(page, 'Find models').click();
  // The first model found fills the field, so type only after that.
  await expect(guide(page).getByRole('combobox', { name: 'Model' })).toHaveValue('llama3.3');
  await guide(page).getByRole('combobox', { name: 'Model' }).fill('qwen3:8b');
  await button(page, 'Connect').click();
  await expect(guide(page)).toContainText('In use: qwen3:8b (Local)');
  await button(page, 'Continue').click();

  // 3. The first part. The guide makes room for the project it asks for.
  await expect(guide(page).getByRole('heading', { name: 'Your first part: a motor mount' })).toBeVisible();
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/first'));
  await button(page, 'New project…').click();
  await makeEmpty(page);
  await expect(button(page, 'Write the request')).toBeVisible();
  const [over, model] = [await guide(page).boundingBox(), await page.locator('canvas').boundingBox()];
  expect(over!.y + over!.height, 'the guide covers no part of the model').toBeLessThanOrEqual(model!.y + 1);

  await button(page, 'Write the request').click();
  await expect(box(page)).toBeFocused();
  await expect(box(page)).toHaveValue(/a flat plate, 50 x 40 mm and 4 mm thick.*two 9\.5 mm in front of and behind it/s);
  const whole = await box(page).evaluate((b) => b.scrollHeight <= b.clientHeight);
  expect(whole, 'the box shows the whole request').toBe(true);
  // The user sends it, not the guide.
  expect(await calls(page, 'chat_send')).toEqual([]);
  await page.evaluate((replies) => {
    for (const reply of replies) window.__acwMockCore?.scriptReply(reply);
  }, REPLIES);
  await box(page).press('Enter');
  await expect(guide(page)).toContainText('Read the plan in the chat.');
  await assistant(page).getByRole('button', { name: 'Approve and build' }).click();
  await expect(guide(page)).toContainText('The part is built.');
  await assistant(page).getByRole('button', { name: 'Accept' }).first().click();
  await expect(guide(page)).toContainText('The part passed its checks.');
  // Without a slicer the file is there, but nothing shows the part: the
  // guide says so, until one is installed (F-509).
  await page.evaluate(() => window.__acwMockCore?.installApps([]));
  await button(page, 'Open Motor mount in Bambu Studio').click();
  await expect(guide(page)).toContainText('no slicer was found on this computer.');
  await expect(guide(page)).toContainText('Its file is in the exports folder of your project.');
  await page.evaluate(() => window.__acwMockCore?.installApps(['bambustudio']));
  await button(page, 'Open Motor mount in the slicer').click();
  await expect(guide(page)).toContainText('Your part is ready to print. In your slicer, pick the printer');
  await expect(guide(page)).toContainText('It took 9 min from the first start.');
  await expect(steps(page).nth(2)).toHaveAccessibleName('First part done');
  await button(page, 'Continue').click();

  // 4. The coupon, for the printer and material of the part.
  await expect(guide(page)).toContainText('default fits of the Bambu Lab P1P with PLA');
  await button(page, 'Save coupon…').click();
  await expect(guide(page)).toContainText('on the same plate as the part');
  await button(page, 'Enter the results…').click();
  const wizard = settings(page).getByRole('region', { name: 'Calibration', exact: true });
  await expect(wizard).toContainText('Print its three pieces in PLA on the Bambu Lab P1P');
  for (const [row, fits] of [
    ['Printed peg', PEG],
    ['6 mm steel pin', STEEL],
  ] as const) {
    for (const [i, fit] of fits.entries()) {
      await wizard.getByLabel(`${row} in the ${HOLES[i]} mm hole`).selectOption(fit);
    }
  }
  await settings(page).getByRole('button', { name: 'Save calibration' }).click();
  await settings(page).getByRole('button', { name: 'Close settings' }).click();
  await expect(guide(page)).toContainText('one click on “Use calibrated fits” updates the part');
  await button(page, 'Show the checks').click();
  await page.getByRole('button', { name: 'Use calibrated fits' }).click();
  await expect(guide(page)).toContainText('New projects start with your measured fits.');

  await button(page, 'Finish').click();
  await expect(guide(page)).toHaveCount(0);
  expect(await calls(page, 'first_run_set')).toEqual([{ open: false }]);
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('an API key is saved and connected in one click, and leaves the window (F-306)', async ({ page }) => {
  await firstStart(page);
  await steps(page).nth(1).click();
  await button(page, 'Claude API key').click();
  await expect(button(page, 'Connect')).toBeDisabled();
  // A key the service refuses is no connection the guide goes on with.
  await page.evaluate(() => {
    window.__acwMockCore?.detectAs('anthropic', 'claude-sonnet-5-5', { code: 'model_refused', detail: 'invalid x-api-key' });
  });
  const key = guide(page).getByRole('textbox', { name: 'API key' });
  await key.fill('sk-test-1');
  await button(page, 'Save key and connect').click();
  await expect(guide(page)).toContainText('The model did not answer the connection test.');
  await expect(guide(page)).toContainText('invalid x-api-key');
  await expect(key).toHaveValue('');
  await expect(button(page, 'Continue')).toBeDisabled();

  await page.evaluate(() => {
    window.__acwMockCore?.detectAs('anthropic', 'claude-sonnet-5-5', { source: 'anthropic_api', found: { tools: true } });
  });
  await key.fill('sk-test-2');
  await key.press('Enter');
  await expect(guide(page)).toContainText('In use: Sonnet 5.5 (Claude API)');
  await expect(key).toHaveValue('');
  await expect(button(page, 'Continue')).toBeEnabled();
});

test('Claude on the plan connects once it is signed in, and local-only mode turns the cloud off (F-304, F-313)', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() => {
    window.__acwMockCore?.setClaudeCode(true, false);
    window.__acwMockCore?.connectModel(null);
    window.__acwMockCore?.firstStart(512);
  });
  await steps(page).nth(1).click();
  await expect(button(page, 'Claude plan')).toHaveAttribute('aria-pressed', 'true');
  await expect(guide(page)).toContainText('is not signed in');
  await expect(button(page, 'Connect')).toBeDisabled();
  await page.evaluate(() => window.__acwMockCore?.setClaudeCode(true, true));
  await button(page, 'Check again').click();
  await button(page, 'Connect').click();
  await expect(guide(page)).toContainText('In use: Sonnet 5.5 (Claude plan)');
  await expect(button(page, 'Continue')).toBeEnabled();

  await page.keyboard.press('Control+K');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('Local-only');
  await page.keyboard.press('Enter');
  await expect(guide(page)).toContainText('Local-only mode is on, so the picked model is out of reach.');
  await expect(button(page, 'Continue')).toBeDisabled();
});

test('the guide closes, and opens again from the settings and the palette (NF-20)', async ({ page }) => {
  const { errors } = await open(page);
  // An app in use shows no guide by itself.
  await expect(guide(page)).toHaveCount(0);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await settings(page).getByRole('button', { name: 'Getting started' }).click();
  await expect(settings(page)).toHaveCount(0);
  await expect(guide(page)).toBeVisible();

  // The settings show the same printers list over the guide's own.
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await settings(page).getByRole('button', { name: 'Printers and calibration' }).click();
  await expect(settings(page).getByRole('button', { name: 'Use for new projects' }).first()).toBeVisible();
  await settings(page).getByRole('button', { name: 'Close settings' }).click();
  await expect(button(page, /^Continue with /)).toBeVisible();

  await button(page, 'Close the guide').click();
  await expect(guide(page)).toHaveCount(0);
  await page.keyboard.press('Control+K');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('Getting started');
  await page.keyboard.press('Enter');
  await expect(guide(page)).toBeVisible();
  expect(errors).toEqual([]);
});

test('a request keeps what the user typed, and a finding asks for a fix', async ({ page }) => {
  await open(page);
  await page.evaluate(() => {
    window.__acwMockCore?.firstStart(512);
    window.__acwMockCore?.pickFolder('/projects/first');
  });
  await steps(page).nth(2).click();
  await button(page, 'New project…').click();
  await makeEmpty(page);
  await box(page).fill('Use metric screws.');
  await button(page, 'Write the request').click();
  await expect(box(page)).toHaveValue(/^Use metric screws\.\n\nMake a motor mount for a 28 mm/);
  // Asked twice, it is written once.
  await button(page, 'Write the request').click();
  expect((await box(page).inputValue()).match(/Make a motor mount/g)).toHaveLength(1);

  await page.evaluate((replies) => {
    window.__acwMockCore?.checkAs('motor_mount', [
      { check: 'overhang', status: 'warn', angle_deg: 62, limit_deg: 45, faces: ['plate.end'] },
    ]);
    for (const reply of replies) window.__acwMockCore?.scriptReply(reply);
  }, REPLIES);
  await box(page).press('Enter');
  await assistant(page).getByRole('button', { name: 'Approve and build' }).click();
  await assistant(page).getByRole('button', { name: 'Accept' }).first().click();
  await expect(guide(page)).toContainText('The checks found something.');
  await button(page, 'Show the checks').click();
  await expect(page.getByRole('tab', { name: 'Checks' })).toHaveAttribute('aria-selected', 'true');
});
