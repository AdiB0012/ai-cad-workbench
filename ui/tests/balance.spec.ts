import { expect, test, type Locator, type Page } from '@playwright/test';
import { heldReply, open } from './app';

// Balance in Analyze mode (F-406, F-608): what the whole car weighs and what
// is missing from that, what each axle carries, what pushing the battery does
// to it, whether the battery comes out, and how long the cables have to be.
// The mocked project `racer` has wheels on two axles; each test puts a
// battery, a speed controller and a servo between them.

const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const side = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const bar = (page: Page) => page.getByRole('toolbar', { name: 'Analyze tools' });
const results = (page: Page) => side(page).locator('[data-results="balance"]');
const card = (page: Page, name: 'weight' | 'axles' | 'battery' | 'cables') => results(page).locator(`[data-card="${name}"]`);
const line = (page: Page, label: string | RegExp) => results(page).locator('dl > div').filter({ has: page.locator('dt').getByText(label) }).locator('dd');
const button = (page: Page, name: string) => results(page).getByRole('button', { name, exact: true });
const handle = (page: Page) => page.getByRole('main').getByRole('slider', { name: 'Drag Battery ahead or back' });
const slider = (page: Page) => card(page, 'battery').getByRole('slider', { name: 'Move Battery' });
const share = (page: Page) => card(page, 'axles').locator('.main strong');
const undo = (page: Page) => page.getByRole('banner').getByRole('button', { name: 'Undo' });
const marks = (page: Page) => page.evaluate(() => window.__acwScene!.marksShown);
const slices = (page: Page) => page.evaluate(async () => (await window.__acwMockCore!.invoke('project_snapshot')).slices);
const sent = (page: Page) =>
  page.evaluate(() => window.__acwMockCore!.calls.filter((c) => c.command === 'edit_call').map((c) => c.args as { tool: string; input: Record<string, unknown>; label: string }));

/** The button cannot be pressed now, and its tooltip says why. */
async function whyNot(button: Locator, why: string) {
  await expect(button).toBeDisabled();
  await expect(button).toHaveAttribute('title', why);
}

async function edit(page: Page, tool: string, input: Record<string, unknown>) {
  const answer = await page.evaluate(
    async ({ tool, input }) => {
      const core = window.__acwMockCore!;
      const { slices } = await core.invoke('project_snapshot');
      return core.invoke('edit_call', { tool, input, label: tool, based_on: slices.project!.revision });
    },
    { tool, input } as { tool: string; input: Record<string, never> },
  );
  expect(answer.result.ok, JSON.stringify(answer.result.error)).toBe(true);
}

/** Opens the car with what is bought for it, in Balance. */
async function openCar(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => {
    window.__acwMockCore!.connectModel(null);
    window.__acwMockCore!.pickFolder('/projects/racer');
  });
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText('racer');
  await edit(page, 'place_part', { part: 'battery', component: 'gens-ace-redline-2s-5000', on: { skeleton: 'floor' }, offset_mm: [-60, 0, 5] });
  await edit(page, 'place_part', { part: 'esc', component: 'hobbywing-quicrun-wp-1060', on: { skeleton: 'floor' }, offset_mm: [60, 30, 5] });
  await edit(page, 'place_part', { part: 'servo', component: 'hitec-hs-422', on: { skeleton: 'floor' }, offset_mm: [150, 0, 5] });
  // A new part is framed alone when it first shows. So all of them show before the mode changes, which frames the car.
  await expect(canvas(page)).toHaveAttribute('data-bodies', '7');
  await page.keyboard.press('Control+4');
  await bar(page).getByRole('button', { name: 'Balance', exact: true }).click();
  await expect(results(page)).toBeVisible();
  return opened;
}

/** The two shares as they show, front first. */
const shares = async (page: Page) => (await share(page).innerText()).split(' : ').map(Number) as [number, number];

test('Balance weighs everything that has a place, and names what is missing', async ({ page }) => {
  const { errors, outside } = await openCar(page);
  await expect(card(page, 'weight').locator('.main')).toContainText('So far');
  const { balance } = await slices(page);
  // What each kind weighs adds up to what everything does.
  expect(balance.printed.mass_g + balance.components.mass_g).toBeCloseTo(balance.all!.mass_g, 6);
  await expect(card(page, 'weight').locator('.main strong')).toHaveText(`≈ ${balance.all!.mass_g.toFixed(1)} g`);
  await expect(line(page, 'Components, 3')).toHaveText('≈ 308.5 g');
  await expect(card(page, 'weight').getByRole('listitem')).toHaveText([/^Rear wing: has no place yet, ≈ [\d.]+ g$/]);
  // The panel on the left has the same sum.
  await expect(project(page).locator('[data-action="analyze.all"]')).toContainText(`≈ ${balance.all!.mass_g.toFixed(1)} g`);

  const [front, rear] = await shares(page);
  expect(front + rear).toBeCloseTo(100, 6);
  await expect(line(page, 'Ahead of the rear axle')).toHaveText(/^[\d.]+ mm$/);
  await expect(line(page, 'Above the ground')).toHaveText(/^[\d.]+ mm$/);
  // The view marks the centre, and what each axle carries.
  const drawn = await marks(page);
  expect(drawn.centre!.at).toEqual(balance.all!.centre_mm);
  expect(drawn.tags.map(({ label }) => label)).toEqual([expect.stringMatching(new RegExp(`^Front \\d+ g, ${front} %$`)), expect.stringMatching(/^Rear \d+ g, /)]);
  await expect(page.getByRole('main').getByText('Bought or imported', { exact: true })).toBeVisible();

  // Nothing here changes the project by itself, whatever is selected: one part shows with its mass.
  await project(page).locator('[data-analyze-part="chassis"]').getByRole('button').click();
  await expect(side(page).locator('[data-results="mass"]')).toBeVisible();
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('A component without a weight and a rebuild that is waited for make the sum incomplete', async ({ page }) => {
  await openCar(page);
  await edit(page, 'place_part', { part: 'spare', component: 'hsp-02024-differential', on: { skeleton: 'floor' }, offset_mm: [0, 0, 5] });
  await expect(card(page, 'weight').getByRole('listitem').filter({ hasText: 'its data has no weight' })).toHaveText('Spare: its data has no weight');

  await page.evaluate(() => window.__acwMockCore!.balance({ waits: true, missing: [] }));
  await expect(card(page, 'weight').getByRole('status')).toHaveText('Parts are being rebuilt. The values are without them.');
  await expect(card(page, 'weight').locator('.main')).toContainText('So far');
  await page.evaluate(() => window.__acwMockCore!.balance({ missing: [] }));
  await expect(card(page, 'weight').locator('.main')).toContainText('Together');

  await page.evaluate(() => window.__acwMockCore!.balance({ axles: { state: 'more' } }));
  await expect(card(page, 'axles')).toContainText('There are more than two axles.');
  await page.evaluate(() => window.__acwMockCore!.balance({ axles: { state: 'none' } }));
  await expect(card(page, 'axles')).toContainText('The app does not know the axles yet.');
  await expect(handle(page)).toHaveCount(0);
  await expect(slider(page)).toHaveCount(0);
});

test('The wanted share is a parameter, and the Checks tab says whether it holds', async ({ page }) => {
  await openCar(page);
  const field = card(page, 'axles').getByRole('textbox', { name: 'Wanted at the front' });
  await whyNot(button(page, 'To the wanted split'), 'Enter the wanted share first.');
  await field.fill('120');
  await expect(card(page, 'axles').getByRole('alert')).toHaveText('A share is a number from 1 to 99.');
  await field.fill('50');
  await field.press('Enter');
  await expect.poll(async () => (await sent(page)).at(-1)).toMatchObject({ tool: 'set_parameter', input: { name: 'front_weight_pct', value: '50' } });
  await expect(card(page, 'axles').locator('.wants')).toHaveText(/^[\d.]+ points too much at the front$/);
  await expect(card(page, 'axles').locator('.aim')).toBeAttached();

  // The rear wing has no place. The check warns without it too, and says so.
  await page.keyboard.press('Control+2');
  const check = page.locator('[data-check="balance"]');
  await expect(check).toHaveAttribute('data-status', 'warn');
  await expect(check).toContainText('so far, and 50 % is wanted at the front');
  await expect(check).toContainText('Not everything has a weight and a place: 1 missing.');
  await page.evaluate(() => window.__acwMockCore!.balance({ missing: [] }));
  await expect(check).not.toContainText('so far');
  await expect(check).toContainText('and 50 % is wanted at the front');
  await check.getByRole('button', { name: 'Show…' }).click();
  await expect(results(page)).toBeVisible();

  await field.fill('');
  await field.press('Enter');
  await expect.poll(async () => (await sent(page)).at(-1)).toMatchObject({ tool: 'delete_parameter', input: { name: 'front_weight_pct' } });
  await expect(card(page, 'axles').locator('.wants')).toHaveCount(0);
});

test('Pushing the battery shows the split at once, and moves nothing until it is kept', async ({ page }) => {
  await openCar(page);
  await expect(card(page, 'battery')).toContainText('10 mm ahead: +0.6 points at the front');
  const before = await shares(page);
  const edits = (await sent(page)).length;
  await expect(button(page, 'Keep this place')).toHaveCount(0);

  // The handle on the battery: ten steps ahead with the page key, as a slider does.
  await handle(page).focus();
  await page.keyboard.press('PageUp');
  await expect(card(page, 'battery')).toContainText('10 mm ahead');
  await expect(card(page, 'axles').locator('.was')).toHaveText(`Before: ${before.join(' : ')}`);
  expect((await shares(page))[0]).toBeCloseTo(before[0] + 0.6, 1);
  expect((await sent(page)).length).toBe(edits);
  await button(page, 'Back').click();
  await expect(card(page, 'axles').locator('.was')).toHaveCount(0);
  expect(await shares(page)).toEqual(before);

  // Dragged along the car, the numbers follow.
  const held = (await handle(page).boundingBox())!;
  const ahead = await page.evaluate(() => [window.__acwScene!.screenPoint([0, 0, 30]), window.__acwScene!.screenPoint([50, 0, 30])]);
  const [dx, dy] = [ahead[1]![0] - ahead[0]![0], ahead[1]![1] - ahead[0]![1]];
  const [x, y] = [held.x + held.width / 2, held.y + held.height / 2];
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + dx, y + dy, { steps: 4 });
  await expect.poll(async () => (await shares(page))[0]).toBeGreaterThan(before[0] + 2);
  await page.mouse.up();
  const mm = Number(await handle(page).getAttribute('aria-valuenow'));
  expect(mm).toBeGreaterThan(35);
  const then = await shares(page);

  await button(page, 'Keep this place').click();
  await expect(card(page, 'axles').locator('.was')).toHaveCount(0);
  await expect(button(page, 'Keep this place')).toHaveCount(0);
  expect(await shares(page)).toEqual(then);
  const made = await sent(page);
  expect(made.length).toBe(edits + 1);
  expect(made.at(-1)).toMatchObject({ tool: 'nudge_part', input: { place: 'battery', by_mm: [mm, 0, 0] }, label: `Move Battery ${mm} mm ahead` });

  // One undo step.
  await undo(page).click();
  await expect.poll(() => shares(page)).toEqual(before);
});

test('One click pushes the battery to where the split is as wanted', async ({ page }) => {
  await openCar(page);
  const field = card(page, 'axles').getByRole('textbox', { name: 'Wanted at the front' });
  await field.fill('60');
  await field.press('Enter');
  await button(page, 'To the wanted split').click();
  await expect(card(page, 'axles').locator('.wants')).toHaveText('As wanted');
  expect((await shares(page))[0]).toBeCloseTo(60, 0);
  await button(page, 'Back').click();
  // Further than an axle no battery goes.
  await field.fill('90');
  await field.press('Enter');
  await whyNot(button(page, 'To the wanted split'), 'It would have to go past an axle.');
  // Leaving Balance drops a push that nobody kept.
  await slider(page).focus();
  await page.keyboard.press('ArrowRight');
  await expect(button(page, 'Keep this place')).toBeEnabled();
  await bar(page).getByRole('button', { name: 'Mass', exact: true }).click();
  await bar(page).getByRole('button', { name: 'Balance', exact: true }).click();
  await expect(card(page, 'battery')).toContainText('where it stands');
});

test('Whether the battery comes out by itself, and what is in the way', async ({ page }) => {
  await openCar(page);
  const what = { place: 'battery', part: 'battery', item: 'battery', body: null, faces: [] };
  await page.evaluate((what) => window.__acwMockCore!.balance({}, [{ what, way: [0, 0, 1], by: [] }]), what);
  await expect(card(page, 'battery').locator('.access')).toHaveText('Comes out upwards, with nothing else taken off');
  await page.evaluate((what) => window.__acwMockCore!.balance({}, [{ what, way: [0, 1, 0], by: [] }]), what);
  await expect(card(page, 'battery').locator('.access')).toHaveText('Comes out to the left, with nothing else taken off');

  const by = [{ place: 'nose', part: 'nose', item: null, body: null, faces: [] }];
  await page.evaluate(({ what, by }) => window.__acwMockCore!.balance({}, [{ what, way: [0, 0, 1], by }]), { what, by });
  await expect(card(page, 'battery').locator('.access')).toHaveText('Does not come out by itself. In the way: Nose');
  // The Checks tab says so in every mode.
  const check = page.locator('[data-check^="battery"]');
  await expect(check).toHaveAttribute('data-status', 'warn');
  await expect(check).toContainText('Take out Battery');
  await page.evaluate(() => window.__acwMockCore!.comparing(1));
  await expect(card(page, 'battery').locator('.access')).toHaveText('Looking whether it comes out…');
});

test('The user names what is connected, and each cable has a length', async ({ page }) => {
  await openCar(page);
  const [from, to] = [card(page, 'cables').getByRole('combobox', { name: 'From' }), card(page, 'cables').getByRole('combobox', { name: 'To' })];
  await whyNot(button(page, 'Add cable'), 'Pick the two components it connects.');
  await from.selectOption({ label: 'Battery, Gens Ace Redline 2.0 2S 5000 mAh hardcase' });
  await to.selectOption({ label: 'Battery, Gens Ace Redline 2.0 2S 5000 mAh hardcase' });
  await whyNot(button(page, 'Add cable'), 'A cable goes from one component to another.');
  await to.selectOption({ label: 'Esc, Hobbywing QuicRun WP 1060 Brushed' });
  await button(page, 'Add cable').click();
  const cable = card(page, 'cables').locator('[data-cable="battery_to_esc"]');
  await expect(cable).toContainText('Battery to Esc');
  const { balance } = await slices(page);
  const { way_mm, cut_mm, corners } = balance.cables[0]!.run!;
  expect(cut_mm).toBe(Math.ceil(way_mm * 1.1));
  await expect(cable.locator('.main strong')).toHaveText(`${cut_mm} mm`);
  await expect(cable).toContainText(`${Math.round(way_mm)} mm of way, and 10 % more`);
  await expect(card(page, 'cables')).toContainText('Measured from the middle of a component');
  // The view draws its way, and a push of the battery makes it shorter.
  expect((await marks(page)).ways).toEqual([corners]);
  await handle(page).focus();
  await page.keyboard.press('PageUp');
  await expect(cable.locator('.main strong')).toHaveText(`${Math.ceil((way_mm - 10) * 1.1)} mm`);
  await button(page, 'Back').click();

  const margin = cable.getByRole('textbox', { name: 'Margin of Battery to Esc in %' });
  await margin.fill('120');
  await expect(cable.getByRole('alert')).toHaveText('A margin is 0 to 100 %.');
  await margin.fill('50');
  await margin.press('Enter');
  await expect(cable.locator('.main strong')).toHaveText(`${Math.ceil(way_mm * 1.5)} mm`);
  expect((await sent(page)).at(-1)).toMatchObject({ tool: 'set_cable', input: { name: 'battery_to_esc', from: { place: 'battery' }, to: { place: 'esc' }, margin_pct: 50 } });

  // An end that stands nowhere leaves the cable without a length.
  await edit(page, 'place_part', { part: 'esc' });
  await expect(cable).toContainText('One of its ends has no place now.');
  await undo(page).click();
  await cable.getByRole('button', { name: 'Remove' }).click();
  await expect(cable).toHaveCount(0);
  await expect(card(page, 'cables')).toContainText('Name what is connected');
  expect((await marks(page)).ways).toEqual([]);
});

test('A change of the assistant shows what it does to the car before it is accepted', async ({ page }) => {
  await openCar(page);
  await page.evaluate(() => {
    const core = window.__acwMockCore!;
    core.connectModel('Mock model');
    const call = { state: 'ok' as const, code: null, detail: null };
    core.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input: { steps: ['Move the battery'], assertions: [{ id: 'one', kind: 'bodies', part: 'battery', min: 0, max: 1 }] }, ...call }] });
    core.scriptReply({ pieces: ['Building.'], calls: [{ id: 'a', tool: 'place_part', input: { part: 'battery', on: { skeleton: 'floor' }, offset_mm: [-10, 0, 5] }, ...call }] });
    core.scriptReply({ pieces: ['Built.'] });
  });
  const before = await shares(page);
  // Nobody can push the battery while a change waits.
  await handle(page).focus();
  await page.keyboard.press('ArrowRight');
  await expect(button(page, 'Keep this place')).toBeVisible();
  await side(page).getByRole('tab', { name: 'Assistant' }).click();
  await side(page).getByRole('textbox', { name: 'Message to the assistant' }).fill('Battery 50 mm ahead');
  await page.keyboard.press('Enter');
  await side(page).getByRole('region', { name: 'Plan from the assistant' }).getByRole('button', { name: 'Approve' }).click();
  await expect(side(page).getByRole('group', { name: "The assistant's change" }).getByRole('button', { name: 'Accept' })).toBeVisible();
  // The window stays in Balance, which shows the part where it will stand.
  await expect(bar(page).getByRole('button', { name: 'Balance', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await side(page).getByRole('tab', { name: 'Results' }).click();
  await expect(card(page, 'axles').locator('.was')).toHaveText(`Before: ${before.join(' : ')}`);
  expect((await shares(page))[0]).toBeGreaterThan(before[0] + 2);
  await expect(slider(page)).toBeDisabled();
  await expect(handle(page)).toHaveCount(0);
});

test('nobody pushes the battery while the assistant works', async ({ page }) => {
  await openCar(page);
  await expect(handle(page)).toBeVisible();
  await page.evaluate(() => window.__acwMockCore!.connectModel('Mock model'));
  const answer = await heldReply(page, { pieces: ['It is.'] });
  await side(page).getByRole('tab', { name: 'Assistant' }).click();
  await side(page).getByRole('textbox', { name: 'Message to the assistant' }).fill('Is the car well balanced?');
  await page.keyboard.press('Enter');
  await side(page).getByRole('tab', { name: 'Results' }).click();
  await expect(slider(page)).toBeDisabled();
  await expect(handle(page)).toHaveCount(0);
  await answer();
  await expect(slider(page)).toBeEnabled();
  await expect(handle(page)).toBeVisible();
});

test('Balance in German', async ({ page }) => {
  await openCar(page);
  await page.keyboard.press('Control+Comma');
  await page.getByRole('dialog').getByRole('button', { name: 'Deutsch' }).click();
  await page.keyboard.press('Escape');
  const seite = page.getByRole('complementary', { name: 'Assistent', exact: true }).locator('[data-results="balance"]');
  await expect(seite.locator('[data-card="weight"]')).toContainText('Nicht vollständig. In der Summe fehlt:');
  await expect(seite.locator('[data-card="battery"]')).toContainText('10 mm nach vorne: vorne +0,6 Punkte');
  await expect(seite.locator('[data-card="axles"] .main strong')).toHaveText(/^\d+,\d : \d+,\d$/);
});
