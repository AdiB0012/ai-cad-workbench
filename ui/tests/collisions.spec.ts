import { expect, test, type Page } from '@playwright/test';
import { open, steps } from './app';

// Which placed parts run into each other or come too near (F-112): the
// Interference button of Assemble mode, the rows of the Checks tab, the
// clearance the user sets and the place of a finding in the 3D view. The
// mocked core compares boxes. In its project `buggy` no two parts overlap:
// the chassis is 110 mm wide and 6 mm high, the wheels stand beside it.

const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const tool = (page: Page, name: string) => page.getByRole('toolbar', { name: 'Assemble tools' }).getByRole('button', { name, exact: true });
const mode = (page: Page, name: string) => page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name });
const assembly = (page: Page) => page.getByRole('region', { name: 'Assembly', exact: true });
const rowOf = (page: Page, check: string) => assembly(page).locator(`li[data-check=${check}]`);
const clearance = (page: Page) => assembly(page).getByLabel('Clearance');
const card = (page: Page) => page.getByRole('group', { name: 'Collision', exact: true });
const undo = (page: Page) => page.getByRole('banner').getByRole('button', { name: 'Undo' });
const revision = (page: Page) => page.getByRole('contentinfo').getByText(/^Rev \d+$/);

async function openCar(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/buggy'));
  await page.keyboard.press('Control+o');
  await expect(page.getByRole('banner')).toContainText('buggy');
  await page.keyboard.press('Control+2');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '15');
  return opened;
}

/** Moves the front right wheel `by` mm towards the chassis: at 45 mm it touches it. */
async function moveWheel(page: Page, by: number) {
  const form = project(page).getByRole('group', { name: 'wheel_fr' });
  if (!(await form.isVisible())) await project(page).getByRole('button', { name: /^wheel_fr / }).click();
  await form.getByLabel('Offset Y').fill(`-track_width / 2 + ${by}`);
  await form.getByRole('button', { name: 'Apply' }).click();
}

/** Clicks the outside of the front right wheel. */
async function clickWheel(page: Page) {
  const [x, y] = await page.evaluate(() => {
    const scene = window.__acwScene!;
    const { min, max } = scene.boxes().find(({ key }) => key.startsWith('wheel_fr|'))!;
    return scene.screenPoint([(min[0]! + max[0]!) / 2, min[1]!, (min[2]! + max[2]!) / 2]);
  });
  await canvas(page).click({ position: { x: x!, y: y! } });
}

/** Where the camera is. */
const camera = (page: Page) =>
  page.evaluate(() => {
    const { target, direction, distance } = window.__acwScene!.viewpoint;
    return [...target.toArray(), ...direction.toArray(), distance];
  });

const calls = (page: Page) =>
  page.evaluate(() => window.__acwMockCore!.calls.filter((c) => c.command === 'edit_call').map((c) => c.args as { tool: string; input: unknown; label: string }));

test('Interference shows what the core found, and Show marks where two parts overlap', async ({ page }) => {
  const { errors, outside } = await openCar(page);
  await mode(page, 'Design').click();
  await page.keyboard.press('Control+2');
  await tool(page, 'Interference').click();
  await expect(rowOf(page, 'collisions')).toBeFocused();
  await expect(rowOf(page, 'collisions')).toHaveText(/Collisions\s*No two placed parts run into each other\s*Clearance\s*mm\s*Pass/);
  await expect(rowOf(page, 'touching')).toContainText('Chassis and Motor mount');
  await expect(rowOf(page, 'collision')).toHaveCount(0);

  await moveWheel(page, 46);
  await expect(rowOf(page, 'collisions')).toContainText('1 overlap.');
  await expect(rowOf(page, 'collisions')).toHaveAttribute('data-status', 'fail');
  // The wheel stands 10 mm along the chassis, 1 mm deep in it.
  await expect(rowOf(page, 'collision')).toHaveText(/Overlap 60 mm³\s*Chassis \(body\.side\[front\]\) and wheel_fr \(body\.\w+(\[\w+\])?\), 1\.00 mm deep\s*Show\s*Fail/);

  const before = await camera(page);
  const show = rowOf(page, 'collision').getByRole('button', { name: 'Show' });
  await show.click();
  // Two bodies see-through, thirteen faint, and the twelve triangles of the box they share.
  await expect(canvas(page)).toHaveAttribute('data-clash', '2,13,0,12');
  await expect(card(page)).toHaveText(/Chassis and wheel_fr share 60 mm³, 1\.00 mm deep\.\s*Done/);
  await expect(show).toHaveAttribute('aria-pressed', 'true');
  const near = await camera(page);
  // It looks from where it looked before, and nearer.
  expect(near.slice(3, 6).map((x) => x.toFixed(6))).toEqual(before.slice(3, 6).map((x) => x.toFixed(6)));
  expect(near[6]!).toBeLessThan(before[6]! / 2);
  const [x, y] = await page.evaluate(() => window.__acwScene!.screenPoint([175, -54.5, 23]));
  const size = (await canvas(page).boundingBox())!;
  expect(x! > 0 && y! > 0 && x! < size.width && y! < size.height).toBe(true);

  await card(page).getByRole('button', { name: 'Done' }).click();
  await expect(canvas(page)).not.toHaveAttribute('data-clash');
  await expect(card(page)).toHaveCount(0);
  // The view stays the user's: only the marks go.
  expect(await camera(page)).toEqual(near);

  // Undoing the move takes the finding away, and what showed it.
  await show.click();
  await expect(card(page)).toBeVisible();
  await undo(page).click();
  await expect(rowOf(page, 'collision')).toHaveCount(0);
  await expect(rowOf(page, 'collisions')).toHaveAttribute('data-status', 'pass');
  await expect(card(page)).toHaveCount(0);
  await expect(canvas(page)).not.toHaveAttribute('data-clash');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a finding shows both parts as they stand, and ends with what else the view is asked for', async ({ page }) => {
  const { errors } = await openCar(page);
  await moveWheel(page, 60);
  const show = rowOf(page, 'collision').getByRole('button', { name: 'Show' });

  // Apart and hidden, the two would not show how they meet.
  await clickWheel(page);
  await expect(canvas(page)).not.toHaveAttribute('data-marked', '0');
  await page.keyboard.press('h');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '11');
  await tool(page, 'Explode').click();
  await expect(canvas(page)).toHaveAttribute('data-apart', '1.00');
  await show.click();
  await expect(canvas(page)).toHaveAttribute('data-clash', '2,13,0,12');
  await expect(canvas(page)).not.toHaveAttribute('data-apart');
  await expect(tool(page, 'Explode')).toHaveAttribute('aria-pressed', 'false');

  // A picked face keeps no mark there: it would cover what the two share.
  await clickWheel(page);
  await expect(page.getByRole('region', { name: 'Selection' })).toBeVisible();
  await expect(canvas(page)).toHaveAttribute('data-marked', '0');

  await tool(page, 'Explode').click();
  await expect(card(page)).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-apart', '1.00');
  await show.click();
  await expect(card(page)).toBeVisible();
  await show.click();
  await expect(card(page)).toHaveCount(0);

  await show.click();
  await mode(page, 'Design').click();
  await expect(canvas(page)).not.toHaveAttribute('data-clash');
  await mode(page, 'Assemble').click();
  await expect(card(page)).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('the clearance is one undo step, and finds the gaps that are too narrow (F-112)', async ({ page }) => {
  const { errors } = await openCar(page);
  await moveWheel(page, 44.7);
  await expect(revision(page)).toHaveText('Rev 1');
  await expect(rowOf(page, 'collisions')).toHaveAttribute('data-status', 'pass');

  for (const wrong of ['0', '-1', '100.5', 'much']) {
    await clearance(page).fill(wrong);
    await clearance(page).press('Enter');
    await expect(assembly(page).getByRole('alert')).toHaveText('A number above 0, up to 100, or nothing.');
    await expect(clearance(page)).toHaveAttribute('aria-invalid', 'true');
  }
  await clearance(page).press('Escape');
  await expect(clearance(page)).toHaveValue('');
  await expect(revision(page)).toHaveText('Rev 1');

  await clearance(page).fill('0,5');
  await clearance(page).press('Enter');
  await expect(rowOf(page, 'collisions')).toHaveText(/1 gap below 0\.50 mm\.\s*Clearance\s*mm\s*Warning/);
  await expect(rowOf(page, 'collision')).toHaveText(/Gap 0\.30 mm\s*Chassis .* and wheel_fr .*Show\s*Warning/);
  await expect(clearance(page)).toHaveValue('0.5');
  await clearance(page).blur();
  await expect(revision(page)).toHaveText('Rev 2');
  expect((await calls(page)).slice(1)).toEqual([expect.objectContaining({ tool: 'set_clearance', input: { clearance_mm: 0.5 }, label: 'Clearance between parts: 0,5 mm' })]);

  await rowOf(page, 'collision').getByRole('button', { name: 'Show' }).click();
  // The two faces the gap lies between are marked.
  await expect(canvas(page)).toHaveAttribute('data-clash', '2,13,2,0');
  await expect(card(page)).toContainText('Chassis and wheel_fr are 0.30 mm apart.');

  await clearance(page).fill('');
  await clearance(page).blur();
  await expect(rowOf(page, 'collisions')).toHaveAttribute('data-status', 'pass');
  await expect(card(page)).toHaveCount(0);
  await undo(page).click();
  await expect(clearance(page)).toHaveValue('0.5');
  await expect(rowOf(page, 'collision')).toHaveCount(1);
  await page.getByRole('tab', { name: 'History' }).click();
  await expect(steps(page).first()).toContainText('No clearance between parts');
  await expect(steps(page).nth(1)).toContainText('Clearance between parts: 0,5 mm');
  expect(errors).toEqual([]);
});

test('a gap of exactly the clearance is no finding (F-112)', async ({ page }) => {
  const { errors } = await openCar(page);
  await moveWheel(page, 44.7);
  await clearance(page).fill('0.31');
  await clearance(page).press('Enter');
  await expect(rowOf(page, 'collision')).toHaveText(/Gap 0\.30 mm/);
  await clearance(page).fill('0.3');
  await clearance(page).press('Enter');
  await expect(rowOf(page, 'collisions')).toHaveText(/none are nearer than 0\.30 mm\s*Clearance\s*mm\s*Pass/);
  await expect(rowOf(page, 'collision')).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('while the parts are compared, nothing says that all is well', async ({ page }) => {
  const { errors } = await openCar(page);
  await page.evaluate(() => window.__acwMockCore!.comparing(3));
  await expect(rowOf(page, 'collisions')).toHaveText(/Comparing the parts: 3 of \d+ pairs are left…\s*Clearance\s*mm\s*Not checked/);
  await expect(rowOf(page, 'collisions')).toHaveAttribute('data-status', 'none');
  await page.evaluate(() => window.__acwMockCore!.comparing(0));
  await moveWheel(page, 60);
  await rowOf(page, 'collision').getByRole('button', { name: 'Show' }).click();
  await expect(card(page)).toBeVisible();
  const near = await camera(page);
  // The finding shown comes back when the parts are compared again, and the camera does not move for it.
  await page.evaluate(() => window.__acwMockCore!.comparing(1));
  await expect(card(page)).toHaveCount(0);
  await page.evaluate(() => window.__acwMockCore!.comparing(0));
  await expect(card(page)).toBeVisible();
  await expect(canvas(page)).toHaveAttribute('data-clash', '2,13,0,12');
  expect(await camera(page)).toEqual(near);
  expect(errors).toEqual([]);
});

test('the other modes say only when parts collide, and lead to where', async ({ page }) => {
  const { errors } = await openCar(page);
  await mode(page, 'Design').click();
  await expect(assembly(page)).toHaveCount(0);
  await mode(page, 'Assemble').click();
  await moveWheel(page, 60);
  await mode(page, 'Design').click();
  await expect(assembly(page).getByRole('listitem')).toHaveText([/Collisions\s*1 overlap\.\s*Show…\s*Fail/]);
  await assembly(page).getByRole('button', { name: 'Show…' }).click();
  await expect(mode(page, 'Assemble')).toHaveAttribute('aria-pressed', 'true');
  await expect(rowOf(page, 'collisions')).toBeFocused();
  expect(errors).toEqual([]);
});

test('many findings show the first ones, and the palette finds each', async ({ page }) => {
  const { errors } = await openCar(page);
  await clearance(page).fill('100');
  await clearance(page).press('Enter');
  await expect(rowOf(page, 'collision')).toHaveCount(8);
  const more = assembly(page).getByRole('button', { name: /^Show all \d+$/ });
  const all = Number((await more.innerText()).match(/\d+/)![0]);
  expect(all).toBeGreaterThan(8);
  await more.click();
  await expect(rowOf(page, 'collision')).toHaveCount(all);
  // A bought part is named with the part it is in, and shows by itself.
  const battery = rowOf(page, 'collision').filter({ hasText: 'Battery in Battery tray' }).filter({ hasText: 'Engine cover' });
  await battery.first().getByRole('button', { name: 'Show' }).click();
  await expect(card(page)).toContainText('Battery in Battery tray and Engine cover are 35.50 mm apart.');
  await expect(canvas(page)).toHaveAttribute('data-clash', '2,13,2,0');
  await assembly(page).getByRole('button', { name: 'Show fewer' }).click();
  await expect(rowOf(page, 'collision')).toHaveCount(8);
  // Also one the list does not show now (NF-20).
  await mode(page, 'Design').click();
  await page.keyboard.press('Control+k');
  await page.getByRole('combobox', { name: 'Command palette' }).fill('show where battery in battery tray and engine cover');
  await page.keyboard.press('Enter');
  await expect(card(page)).toContainText('Battery in Battery tray and Engine cover');
  expect(errors).toEqual([]);
});

test('no finding shows over a change that waits, and the button says why', async ({ page }) => {
  const { errors } = await openCar(page);
  await moveWheel(page, 60);
  const show = rowOf(page, 'collision').getByRole('button', { name: 'Show' });
  await show.click();
  await expect(card(page)).toBeVisible();

  // The assistant's change takes the view, so the finding ends there.
  await page.evaluate(() => {
    const core = window.__acwMockCore!;
    core.connectModel('Mock model');
    const call = { state: 'ok' as const, code: null, detail: null };
    core.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input: { steps: ['Longer'], assertions: [{ id: 'one', kind: 'no_collisions' }] }, ...call }] });
    core.scriptReply({ pieces: ['Building.'], calls: [{ id: 'c', tool: 'set_parameter', input: { name: 'wheelbase', value: '500 mm' }, ...call }] });
    core.scriptReply({ pieces: ['Built.'] });
  });
  const assistant = page.getByRole('complementary', { name: 'Assistant', exact: true });
  await page.getByRole('tab', { name: 'Assistant' }).click();
  await assistant.getByRole('textbox', { name: 'Message to the assistant' }).fill('Make it longer');
  await page.keyboard.press('Enter');
  await assistant.getByRole('region', { name: 'Plan from the assistant' }).getByRole('button', { name: 'Approve' }).click();
  const decide = assistant.getByRole('group', { name: "The assistant's change" });
  await expect(decide).toBeVisible();
  await expect(card(page)).toHaveCount(0);
  await expect(show).toBeDisabled();
  await expect(show).toHaveAttribute('title', 'Accept or reject the preview first.');

  await decide.getByRole('button', { name: 'Reject' }).click();
  await show.click();
  await expect(card(page)).toBeVisible();
  expect(errors).toEqual([]);
});

test('without a place there is nothing to compare, and the button says so', async ({ page }) => {
  const { errors } = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/racer'));
  await page.keyboard.press('Control+o');
  await expect(page.getByRole('banner')).toContainText('racer');
  await page.keyboard.press('Control+2');
  await expect(tool(page, 'Interference')).toBeVisible();
  for (;;) {
    const place = project(page).locator('[data-place]').first();
    if ((await place.count()) === 0) break;
    const left = await project(page).locator('[data-place]').count();
    await place.getByRole('button').first().click();
    await project(page).getByRole('button', { name: 'Take out' }).click();
    await expect(project(page).locator('[data-place]')).toHaveCount(left - 1);
  }
  await expect(tool(page, 'Interference')).toBeDisabled();
  await expect(tool(page, 'Interference')).toHaveAttribute('title', 'Place the parts on the skeleton first.');
  await expect(rowOf(page, 'collisions')).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('the plan card names the collisions it asks for, and the ones the app looked for by itself (F-204, F-112)', async ({ page }) => {
  const { errors } = await openCar(page);
  const said = 'chassis and wheel_fr overlap by 60 mm3 at 175, -54.5, 23';
  // A check that holds says what it left out all the same.
  const leftOut = 'nose has no place yet, so nothing was compared with it: whether it runs into another part is not known';
  await page.evaluate(({ said: detail, leftOut: left }) => {
    const input = {
      summary: 'The wheels nearer to the chassis',
      steps: ['Move the wheels'],
      assertions: [
        { id: 'free', kind: 'no_collisions', part: 'chassis', min_mm: 0.5 },
        { id: 'prints', kind: 'checks_pass', part: 'wheel' },
      ],
    };
    const core = window.__acwMockCore;
    core?.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input, state: 'ok', code: null, detail: null }] });
    // A failed Verify sends the model back at once, three rounds in all: the last one stays.
    for (let round = 0; round < 3; round += 1) {
      core?.scriptReply({
        pieces: ['Built.'],
        verdict: {
          checks: [
            { id: 'free', status: 'passed', measured_mm: null, detail: left },
            { id: 'prints', status: 'passed', measured_mm: null, detail: null },
            { id: 'assembly.collisions', status: 'failed', measured_mm: null, detail },
          ],
        },
      });
    }
  }, { said, leftOut });
  const assistant = page.getByRole('complementary', { name: 'Assistant', exact: true });
  await assistant.getByRole('tab', { name: 'Assistant' }).click();
  const box = assistant.getByRole('textbox', { name: 'Message to the assistant' });
  await box.fill('Move the wheels in.');
  await box.press('Enter');
  const plan = assistant.getByRole('region', { name: 'Plan from the assistant' });
  await plan.getByRole('button', { name: 'Approve and build' }).click();
  await expect(plan).toContainText('The app checked the build 3 times.');
  await expect(plan.getByRole('list', { name: 'Done when' }).getByRole('listitem')).toHaveText([
    new RegExp(`Holds\\s*Chassis: runs into no other part, with at least 0\\.5 mm between them\\s*${leftOut}`),
    /Holds\s*Wheel: the print checks pass/,
    new RegExp(`Fails\\s*No two placed parts run into each other\\s*${said}`),
  ]);
  expect(errors).toEqual([]);
});

test('the plan card warns of a screw that no key reaches, and the last message names it (F-204, F-112)', async ({ page }) => {
  const { errors } = await openCar(page);
  const said = 'no key reaches screws[s1] in motor_mount: engine_cover is in the way after 32 mm, and the key needs 57.2 mm';
  await page.evaluate((detail) => {
    const input = {
      summary: 'The cover on the car',
      steps: ['Place the cover'],
      assertions: [
        { id: 'whole', kind: 'can_be_assembled' },
        { id: 'mount', kind: 'can_be_assembled', part: 'motor_mount' },
      ],
    };
    const core = window.__acwMockCore;
    core?.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input, state: 'ok', code: null, detail: null }] });
    core?.scriptReply({
      pieces: ['Built.'],
      verdict: {
        checks: [
          { id: 'whole', status: 'passed', measured_mm: null, detail: 'nose has no place yet, so whether it can be put in is not known' },
          { id: 'mount', status: 'passed', measured_mm: null, detail: null },
          { id: 'assembly.order', status: 'warned', measured_mm: null, detail },
        ],
      },
    });
    // A warning goes back to the model, which leaves the build as it is.
    core?.scriptReply({ pieces: ['The cover is on. No key reaches the screw under it.'] });
  }, said);
  const assistant = page.getByRole('complementary', { name: 'Assistant', exact: true });
  await assistant.getByRole('tab', { name: 'Assistant' }).click();
  const box = assistant.getByRole('textbox', { name: 'Message to the assistant' });
  await box.fill('Put the cover on.');
  await box.press('Enter');
  const plan = assistant.getByRole('region', { name: 'Plan from the assistant' });
  await plan.getByRole('button', { name: 'Approve and build' }).click();
  await expect(plan).toContainText('Waits for your decision');
  await expect(assistant).toContainText('No key reaches the screw under it.');
  const checks = plan.getByRole('list', { name: 'Done when' }).getByRole('listitem');
  await expect(checks).toHaveText([
    /Holds\s*Everything can be put together, and a key reaches every screw\s*nose has no place yet, so whether it can be put in is not known/,
    /Holds\s*Motor mount: can be put in, and a key reaches its screws/,
    /Warning\s*Everything can be put together, and a key reaches every screw\s*no key reaches screws\[s1\] in motor_mount: engine_cover is in the way/,
  ]);
  await expect(checks.last()).toHaveAttribute('data-status', 'warned');
  await expect(plan).toContainText('2 of 3 hold');
  await expect(plan).not.toContainText('The app checked the build');
  await page.getByRole('contentinfo', { name: 'Status' }).getByRole('button', { name: 'EN', exact: true }).click();
  await expect(page.getByRole('list', { name: 'Fertig, wenn' }).getByRole('listitem').last()).toContainText(
    'Alles lässt sich zusammenbauen, und jede Schraube ist mit einem Schlüssel erreichbar',
  );
  expect(errors).toEqual([]);
});

test('the plan card says where parts stand, in both languages (F-204, F-111, NF-19)', async ({ page }) => {
  const { errors } = await openCar(page);
  const why = 'the middle of wheel_fr along Y is 80 mm; the plan wants -80.05 to -79.95 mm. Its box reaches from 67.5 to 92.5 mm there';
  await page.evaluate((detail) => {
    const input = {
      summary: 'The wheels at their corners',
      steps: ['Place the wheels'],
      assertions: [
        { id: 'left', kind: 'position', part: 'wheel', place: 'wheel_fl', axis: 'Y', min_mm: 79.95, max_mm: 80.05 },
        { id: 'right', kind: 'position', part: 'wheel', place: 'wheel_fr', axis: 'Y', min_mm: -80.05, max_mm: -79.95 },
        { id: 'high', kind: 'position', part: 'chassis', axis: 'Z', min_mm: 20 },
      ],
    };
    const core = window.__acwMockCore;
    core?.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input, state: 'ok', code: null, detail: null }] });
    for (let round = 0; round < 3; round += 1) {
      core?.scriptReply({
        pieces: ['Built.'],
        verdict: {
          checks: [
            { id: 'left', status: 'passed', measured_mm: 80, detail: null },
            { id: 'right', status: 'failed', measured_mm: 80, detail },
            { id: 'high', status: 'passed', measured_mm: 22, detail: null },
          ],
        },
      });
    }
  }, why);
  const assistant = page.getByRole('complementary', { name: 'Assistant', exact: true });
  await assistant.getByRole('tab', { name: 'Assistant' }).click();
  const box = assistant.getByRole('textbox', { name: 'Message to the assistant' });
  await box.fill('Put the wheels on.');
  await box.press('Enter');
  const plan = assistant.getByRole('region', { name: 'Plan from the assistant' });
  // The user can widen or move the range, also below zero.
  await plan.getByRole('button', { name: 'Edit' }).click();
  await expect(plan.getByLabel('Minimum in mm for right')).toHaveValue('-80.05');
  await plan.getByLabel('Minimum in mm for high').fill('21');
  await plan.getByRole('button', { name: 'Approve and build' }).click();
  await expect(plan).toContainText('The app checked the build 3 times.');
  await expect(plan.getByRole('list', { name: 'Done when' }).getByRole('listitem')).toHaveText([
    /Holds\s*Wheel at wheel_fl: position of its middle along Y, 79\.95 to 80\.05 mm/,
    new RegExp(`Fails\\s*Wheel at wheel_fr: position of its middle along Y, -80\\.05 to -79\\.95 mm\\s*${why}`),
    /Holds\s*Chassis: position of its middle along Z, at least 21 mm/,
  ]);
  await page.getByRole('contentinfo', { name: 'Status' }).getByRole('button', { name: 'EN', exact: true }).click();
  await expect(page.getByRole('list', { name: 'Fertig, wenn' }).getByRole('listitem').first()).toContainText(
    'Wheel an wheel_fl: Lage der Mitte entlang Y, 79.95 bis 80.05 mm',
  );
  expect(errors).toEqual([]);
});

test('fits a small window, and speaks German (NF-19)', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 700 });
  const { errors } = await openCar(page);
  await moveWheel(page, 60);
  await clearance(page).fill('100');
  await clearance(page).press('Enter');
  await expect(rowOf(page, 'collision')).toHaveCount(8);
  await page.getByRole('contentinfo', { name: 'Status' }).getByRole('button', { name: 'EN', exact: true }).click();
  const rows = page.getByRole('region', { name: 'Baugruppe', exact: true });
  await expect(rows.locator('li[data-check=collisions]')).toHaveText(/Kollisionen\s*1 Überschneidung\. \d+ Spalte unter 100,00 mm\.\s*Abstand\s*mm\s*Fehler/);
  await rows.locator('li[data-check=collision]').first().getByRole('button', { name: 'Zeigen' }).click();
  const german = page.getByRole('group', { name: 'Kollision', exact: true });
  await expect(german).toContainText('Chassis und wheel_fr teilen sich 900 mm³, 6,00 mm tief.');
  const [over, view] = [(await german.boundingBox())!, (await canvas(page).boundingBox())!];
  expect(over.x).toBeGreaterThanOrEqual(view.x);
  expect(over.x + over.width).toBeLessThanOrEqual(view.x + view.width);
  // No row is wider than its panel.
  expect(await rows.evaluate((e) => e.scrollWidth <= e.clientWidth)).toBe(true);
  expect(errors).toEqual([]);
});
