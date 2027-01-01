import { expect, test, type Page } from '@playwright/test';
import { expectReason, open } from './app';

// Assemble mode as the mockup draws it (spec section 7, "Modes"): its tool
// bar, the inspector beside the assistant, and the exploded view, which
// moves the parts apart in the view and never in the model (F-109, F-111).
// The mocked project `buggy` is a car of ten parts at thirteen places, with
// a battery in its tray and a screw in its motor mount.

const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const side = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const bar = (page: Page) => page.getByRole('toolbar', { name: 'Assemble tools' });
const tool = (page: Page, name: string) => bar(page).getByRole('button', { name, exact: true });
const tab = (page: Page, name: string) => side(page).getByRole('tab', { name, exact: true });
const mode = (page: Page, name: string) => page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name });
const row = (page: Page, name: string) => project(page).locator(':is([data-layout-parameter], [data-element], [data-place], [data-unplaced])').getByRole('button', { name: new RegExp(`^${name} `) });
const inspector = (page: Page) => side(page).locator('[data-inspected]');
const card = (page: Page, name: string) => side(page).getByRole('region', { name, exact: true });
const apart = (page: Page) => page.getByRole('group', { name: 'Exploded view' });
const slider = (page: Page) => apart(page).getByRole('slider', { name: 'Exploded view' });
const checks = (page: Page) => page.getByRole('region', { name: 'Assembly', exact: true });
const undo = (page: Page) => page.getByRole('banner').getByRole('button', { name: 'Undo' });
const message = (page: Page) => side(page).getByRole('textbox', { name: 'Message to the assistant' });

/** Thirteen places, with the battery and the screw in two of them. */
const BODIES = 15;

async function openCar(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/buggy'));
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText('buggy');
  await page.keyboard.press('Control+2');
  await expect(canvas(page)).toHaveAttribute('data-bodies', String(BODIES));
  return opened;
}

/** Where every body is drawn, and where the camera is. */
const picture = (page: Page) =>
  page.evaluate(() => {
    const scene = window.__acwScene!;
    const { target, direction, distance } = scene.viewpoint;
    return { boxes: scene.boxes(), camera: [...target.toArray(), ...direction.toArray(), distance] };
  });

/** The pairs of bodies that run into each other or touch, by their boxes. */
const together = (page: Page) =>
  page.evaluate(() => {
    const boxes = window.__acwScene!.boxes();
    return boxes.flatMap((a, i) => boxes.slice(i + 1).filter((b) => a.min.every((low, k) => low <= b.max[k]! && b.min[k]! <= a.max[k]!)).map((b) => `${a.key} ${b.key}`));
  });

async function clickAt(page: Page, at: [number, number, number]) {
  const [x, y] = await page.evaluate((p) => window.__acwScene!.screenPoint(p), at);
  await canvas(page).click({ position: { x: x!, y: y! } });
}

/** Clicks the outside of a right wheel where it is drawn. */
async function clickWheel(page: Page, place: string) {
  const { min, max } = (await page.evaluate(() => window.__acwScene!.boxes())).find(({ key }) => key.includes(place))!;
  await clickAt(page, [(min[0]! + max[0]!) / 2, min[1]!, (min[2]! + max[2]!) / 2]);
}

test('the tool bar has the six buttons of the mockup and the guides, and each opens what it is for', async ({ page }) => {
  const { errors, outside } = await openCar(page);
  await expect(bar(page).getByRole('button')).toHaveText(['Place', 'Joint', 'Interface', 'Skeleton', 'Guides', 'Interference', 'Explode']);
  await tool(page, 'Joint').click();
  await expect(project(page).getByRole('group', { name: 'New joint' })).toBeVisible();
  await tool(page, 'Interface').click();
  await expect(project(page).getByRole('group', { name: 'New interface' })).toContainText('Add a plane first');
  await tool(page, 'Place').click();
  await expect(project(page).getByRole('group', { name: 'New place' })).toBeVisible();
  await tool(page, 'Skeleton').click();
  await expect(project(page).getByRole('group', { name: 'New in the skeleton' })).toBeVisible();
  await expect(project(page).getByRole('group', { name: 'New place' })).toHaveCount(0);

  // The left panel in the mockup's order, each section with its count.
  const heads = project(page).locator('.layout').getByRole('heading', { level: 3 });
  await expect(heads).toHaveText([/Skeleton\s*7/, /Interfaces\s*0/, /Joints\s*0/, /Components\s*2/, /Parts\s*13/]);
  await expect(page.getByRole('contentinfo', { name: 'Status' })).toContainText('13 items placed');
  // What is drawn how, below the model.
  await expect(page.getByRole('list', { name: 'What the colours mean' }).getByRole('listitem')).toHaveText(['Printed part', 'Bought or imported', 'Skeleton']);

  // One part alone has nothing to come off.
  await row(page, 'Chassis').click({ button: 'right' });
  await page.getByRole('menuitemcheckbox', { name: 'Show only this part' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
  await expect(tool(page, 'Explode')).toBeDisabled();
  await expectReason(tool(page, 'Explode'), 'Only something of two or more parts in view can come apart.');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('all the way apart, each of ten parts and what is bought for them stands free', async ({ page }) => {
  const { errors } = await openCar(page);
  const stood = await picture(page);
  expect((await together(page)).length).toBeGreaterThan(5);
  const calls = await page.evaluate(() => window.__acwMockCore!.calls.length);

  await tool(page, 'Explode').click();
  await expect(tool(page, 'Explode')).toHaveAttribute('aria-pressed', 'true');
  await expect(canvas(page)).toHaveAttribute('data-apart', '1.00');
  expect((await picture(page)).boxes).toHaveLength(BODIES);
  expect(await together(page)).toEqual([]);
  // The skeleton shows where the parts stand, so it goes while they do not.
  await expect(canvas(page)).toHaveAttribute('data-skeleton', '0');
  // All of it is in the picture.
  const outsideView = await page.evaluate(() => {
    const canvas = document.querySelector('main canvas')!;
    return window.__acwScene!.boxes().filter(({ min, max }) =>
      [min, max].some((corner) => {
        const [x, y] = window.__acwScene!.screenPoint(corner as [number, number, number]);
        return x < 0 || y < 0 || x > canvas.clientWidth || y > canvas.clientHeight;
      }),
    );
  });
  expect(outsideView).toEqual([]);

  // Off again: every part is back to the last bit, and the camera where it was.
  await apart(page).getByRole('button', { name: 'Put together' }).click();
  await expect(apart(page)).toHaveCount(0);
  await expect(canvas(page)).not.toHaveAttribute('data-apart', /./);
  const back = await picture(page);
  expect(back.boxes).toEqual(stood.boxes);
  back.camera.forEach((x, i) => expect(x).toBeCloseTo(stood.camera[i]!, 9));
  await expect(canvas(page)).toHaveAttribute('data-skeleton', '3');
  // Only the view moved (AD-01): the core got nothing but the start page's small picture.
  const sent = await page.evaluate((n) => window.__acwMockCore!.calls.slice(n).map((c) => c.command), calls);
  expect(sent.filter((command) => command !== 'project_picture')).toEqual([]);
  expect(errors).toEqual([]);
});

test('the slider moves the parts along their way, also with the keyboard', async ({ page }) => {
  await openCar(page);
  const stood = await picture(page);
  await tool(page, 'Explode').click();
  await expect(canvas(page)).toHaveAttribute('data-apart', '1.00');
  const whole = await picture(page);

  await slider(page).fill('50');
  await expect(apart(page)).toContainText('50 %');
  await expect(canvas(page)).toHaveAttribute('data-apart', '0.50');
  const half = await picture(page);
  // The camera stays, and each part is half way.
  expect(half.camera).toEqual(whole.camera);
  half.boxes.forEach(({ min }, i) => min.forEach((x, k) => expect(x).toBeCloseTo((stood.boxes[i]!.min[k]! + whole.boxes[i]!.min[k]!) / 2, 3)));

  await slider(page).press('ArrowRight');
  await expect(slider(page)).toHaveAttribute('aria-valuetext', '51 %');
  await slider(page).press('Home');
  await expect(canvas(page)).toHaveAttribute('data-apart', '0.00');
  expect((await picture(page)).boxes).toEqual(stood.boxes);
  await slider(page).press('End');
  await expect(canvas(page)).toHaveAttribute('data-apart', '1.00');
  expect((await picture(page)).boxes).toEqual(whole.boxes);
});

test('the user turns the exploded view, picks in it and measures the car as it stands', async ({ page }) => {
  const { errors } = await openCar(page);
  await tool(page, 'Explode').click();
  await expect(canvas(page)).toHaveAttribute('data-apart', '1.00');
  // A click picks a part where it is drawn.
  await clickWheel(page, 'wheel_fr');
  await expect(inspector(page).getByRole('heading', { level: 2 })).toHaveText('wheel_fr');

  await page.getByRole('button', { name: 'Measure', exact: true }).click();
  await clickWheel(page, 'wheel_fr');
  await clickWheel(page, 'wheel_rr');
  const measured = page.getByRole('region', { name: 'Measurements' });
  await expect(measured.getByRole('status').getByRole('listitem').last()).toHaveText('Gap between the parts: 340.00 mm');
  await expect(measured).toContainText('Measured where the parts stand, not as they are apart.');
  await page.getByRole('button', { name: 'Select', exact: true }).click();

  // From another side, putting it together keeps that side.
  await page.keyboard.press('3');
  const side = (await picture(page)).camera.slice(3, 6);
  await tool(page, 'Explode').click();
  await expect(canvas(page)).not.toHaveAttribute('data-apart', /./);
  (await picture(page)).camera.slice(3, 6).forEach((x, i) => expect(x).toBeCloseTo(side[i]!, 6));
  expect(errors).toEqual([]);
});

test('Explode turned off and on again on the way ends with every part apart, and off with every part in place', async ({ page }) => {
  await openCar(page);
  const stood = await picture(page);
  await tool(page, 'Explode').click();
  await expect(canvas(page)).toHaveAttribute('data-apart', '1.00');
  const whole = await picture(page);
  // Both clicks fall into the way back, which takes 600 ms.
  await page.evaluate(async () => {
    const press = () => document.querySelector<HTMLElement>('[data-action="layout.explode"]')?.click();
    press();
    await new Promise((resolve) => setTimeout(resolve, 150));
    press();
  });
  await expect.poll(async () => Number(await canvas(page).getAttribute('data-apart'))).toBeLessThan(1);
  await expect(canvas(page)).toHaveAttribute('data-apart', '1.00');
  await expect(slider(page)).toHaveValue('100');
  const again = await picture(page);
  expect(again.boxes).toEqual(whole.boxes);
  again.camera.forEach((x, i) => expect(x).toBeCloseTo(whole.camera[i]!, 6));
  await tool(page, 'Explode').click();
  await expect(canvas(page)).not.toHaveAttribute('data-apart', /./);
  const back = await picture(page);
  expect(back.boxes).toEqual(stood.boxes);
  back.camera.forEach((x, i) => expect(x).toBeCloseTo(stood.camera[i]!, 6));
});

test('another project opened from the exploded view is framed as if it had been opened by itself', async ({ page }) => {
  await openCar(page);
  const openRacer = async () => {
    await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/racer'));
    await page.keyboard.press('Control+o');
    await expect(page.getByRole('banner')).toContainText('racer');
    await expect(canvas(page)).toHaveAttribute('data-bodies', '7');
  };
  await openRacer();
  // The way back of the parts would take 600 ms.
  await page.waitForTimeout(800);
  const alone = await picture(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/buggy'));
  await page.keyboard.press('Control+o');
  await expect(canvas(page)).toHaveAttribute('data-bodies', String(BODIES));
  await tool(page, 'Explode').click();
  await expect(canvas(page)).toHaveAttribute('data-apart', '1.00');
  await openRacer();
  await page.waitForTimeout(800);
  expect(await picture(page)).toEqual(alone);
  await expect(apart(page)).toHaveCount(0);
});

test('a hidden part leaves the exploded view, and another mode or a waiting change ends it', async ({ page }) => {
  const { errors } = await openCar(page);
  await tool(page, 'Explode').click();
  await expect(canvas(page)).toHaveAttribute('data-apart', '1.00');
  await row(page, 'Engine cover').click({ button: 'right' });
  await page.getByRole('menuitem', { name: 'Hide this part' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', String(BODIES - 1));
  await expect.poll(() => together(page)).toEqual([]);
  // With one part left there is nothing to take apart, but the way out stays.
  await page.keyboard.press('i');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
  await expect(tool(page, 'Explode')).toBeEnabled();
  await tool(page, 'Explode').click();
  await expect(apart(page)).toHaveCount(0);
  await expect(tool(page, 'Explode')).toBeDisabled();
  await page.keyboard.press('Shift+H');
  await tool(page, 'Explode').click();
  await expect(canvas(page)).toHaveAttribute('data-apart', '1.00');

  await mode(page, 'Design').click();
  await expect(apart(page)).toHaveCount(0);
  await mode(page, 'Assemble').click();
  await expect(apart(page)).toHaveCount(0);
  await expect(canvas(page)).not.toHaveAttribute('data-apart', /./);

  // The parts are back where they stand when a change shows against them.
  await tool(page, 'Explode').click();
  await expect(canvas(page)).toHaveAttribute('data-apart', '1.00');
  await page.evaluate(() => {
    const core = window.__acwMockCore;
    const call = { state: 'ok' as const, code: null, detail: null };
    core?.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input: { steps: ['Move the axles apart'], assertions: [{ id: 'one', kind: 'bodies', part: 'wheel', min: 1, max: 1 }] }, ...call }] });
    core?.scriptReply({ pieces: ['Building.'], calls: [{ id: 'a', tool: 'set_parameter', input: { name: 'wheelbase', value: '500 mm' }, ...call }] });
    core?.scriptReply({ pieces: ['Built.'] });
  });
  await tab(page, 'Assistant').click();
  await message(page).fill('A longer car');
  await page.keyboard.press('Enter');
  await side(page).getByRole('region', { name: 'Plan from the assistant' }).getByRole('button', { name: 'Approve' }).click();
  await expect(side(page).getByRole('group', { name: "The assistant's change" })).toBeVisible();
  await expect(apart(page)).toHaveCount(0);
  await expect(canvas(page)).not.toHaveAttribute('data-apart', /./);
  await expect(tool(page, 'Explode')).toBeDisabled();
  await expectReason(tool(page, 'Explode'), 'Accept or reject the preview first.');
  await side(page).getByRole('group', { name: "The assistant's change" }).getByRole('button', { name: 'Accept' }).click();
  await expect(tool(page, 'Explode')).toBeEnabled();
  expect(errors).toEqual([]);
});

test('the inspector shows a place, an element, a parameter and what is bought', async ({ page }) => {
  const { errors } = await openCar(page);
  await expect(tab(page, 'Inspector')).toHaveAttribute('aria-selected', 'true');
  await expect(side(page)).toContainText('Click a part in the view, or a line in the panel on the left, to see what places it.');

  // The place that was clicked, of the four the part has.
  await clickAt(page, [215, -140, 45]);
  await expect(inspector(page).getByRole('heading', { level: 2 })).toHaveText('wheel_fr');
  await expect(inspector(page)).toContainText('Wheel on front_axle');
  await expect(card(page, 'Inputs').locator('dl > div')).toHaveText([/Stands on\s*front_axle/, /Held by\s*its axis Z/, /Turned round\s*yes/, /Offset Y\s*-track_width \/ 2/]);
  await expect(card(page, 'Result')).toContainText('215.00, -100.00, 45.00 mm');
  await expect(card(page, 'Other places of Wheel').getByRole('row')).toHaveText([/Place\s*Stands on/, /wheel_fl\s*front_axle/, /wheel_rl\s*rear_axle/, /wheel_rr\s*rear_axle/]);
  await expect(card(page, 'Why')).toContainText("The front axle's right wheel");
  // Its inputs change in the form of the left panel.
  await card(page, 'Inputs').getByRole('button', { name: 'Edit' }).click();
  const place = project(page).getByRole('group', { name: 'wheel_fr', exact: true });
  await place.getByLabel('Offset Z').fill('5');
  await place.getByRole('button', { name: 'Apply' }).click();
  await expect(card(page, 'Result')).toContainText('215.00, -100.00, 50.00 mm');
  await undo(page).click();
  await expect(card(page, 'Result')).toContainText('215.00, -100.00, 45.00 mm');

  // A line of the left panel takes over from what is selected, and a click in the view from the line.
  await row(page, 'front_axle').click();
  await expect(inspector(page)).toContainText('Skeleton, axis Y');
  await expect(card(page, 'Inputs').locator('dl > div')).toHaveText([/Along\s*Y/, /Through X\s*wheelbase \/ 2/, /Through Y\s*0 mm/, /Through Z\s*axle_h/]);
  await expect(card(page, 'Result')).toContainText('215.00, 0.00, 45.00 mm');
  await expect(card(page, 'What stands on it').getByRole('row')).toHaveText([/Place\s*Part/, /wheel_fl\s*Wheel/, /wheel_fr\s*Wheel/]);
  // Also when what is clicked was selected all along.
  await clickAt(page, [215, -140, 45]);
  await expect(inspector(page).getByRole('heading', { level: 2 })).toHaveText('wheel_fr');
  await clickAt(page, [-215, -140, 45]);
  await expect(inspector(page).getByRole('heading', { level: 2 })).toHaveText('wheel_rr');
  await row(page, 'wheelbase').click();
  await expect(inspector(page)).toContainText('Parameter of the layout');
  await expect(card(page, 'Used by').getByRole('row')).toHaveText([/Name\s*Kind/, /front_axle\s*Skeleton/, /rear_axle\s*Skeleton/]);

  await project(page).getByRole('button', { name: /^Gens Ace/ }).click();
  await expect(inspector(page)).toContainText('Bought component');
  await expect(card(page, 'Where it is').getByRole('row')).toHaveText([/Part\s*Feature\s*Count/, /Battery tray\s*Battery\s*1/]);
  await inspector(page).getByRole('button', { name: 'Open in the library' }).click();
  await expect(page.getByRole('dialog', { name: 'Component library' })).toContainText('Gens Ace Redline');
  await page.keyboard.press('Escape');
  await clickAt(page, [215, -140, 45]);
  await expect(inspector(page).getByRole('heading', { level: 2 })).toHaveText('wheel_fr');
  expect(errors).toEqual([]);
});

test('a right-click shows the part at the place it was clicked at', async ({ page }) => {
  await openCar(page);
  const [x, y] = await page.evaluate(() => window.__acwScene!.screenPoint([215, -140, 45]));
  await canvas(page).click({ position: { x, y }, button: 'right' });
  await expect(page.getByRole('menuitem', { name: 'Place by this face…' })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(inspector(page).getByRole('heading', { level: 2 })).toHaveText('wheel_fr');
  await row(page, 'wheel_rl').click({ button: 'right' });
  // Escape before the menu is there would take the selection back instead.
  await expect(page.getByRole('menuitem', { name: 'Hide this part' })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(inspector(page).getByRole('heading', { level: 2 })).toHaveText('wheel_rl');
});

test('the assistant keeps its place beside the inspector, and comes forward when it waits', async ({ page }) => {
  const { errors } = await openCar(page);
  await tab(page, 'Assistant').click();
  await expect(message(page)).toBeVisible();
  await message(page).fill('Half a thought');
  await tab(page, 'Inspector').click();
  await expect(message(page)).toBeHidden();
  // Design has no inspector, and the tab chosen in Assemble stays.
  await mode(page, 'Design').click();
  await expect(side(page).getByRole('tab')).toHaveCount(0);
  await expect(message(page)).toHaveValue('Half a thought');
  await mode(page, 'Assemble').click();
  await expect(tab(page, 'Inspector')).toHaveAttribute('aria-selected', 'true');

  // Sent and turned away from at once: the plan comes while the inspector shows.
  await page.evaluate(() => {
    const plan = { steps: ['Wider tyres'], assertions: [{ id: 'wide', kind: 'size', part: 'wheel', axis: 'Z', min_mm: 29, max_mm: 31 }] };
    window.__acwMockCore?.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input: plan, state: 'ok', code: null, detail: null }] });
    const press = (id: string) => document.querySelector<HTMLElement>(`[data-action="${id}"]`)?.click();
    press('chat.send');
    press('layout.showInspector');
  });
  const plan = side(page).getByRole('region', { name: 'Plan from the assistant' });
  await expect(plan).toBeVisible();
  await expect(tab(page, 'Assistant')).toHaveAttribute('aria-selected', 'true');
  // Behind the inspector, the tab says that an answer is waited for.
  await tab(page, 'Inspector').click();
  await expect(tab(page, 'Assistant · waiting')).toBeVisible();
  await expect(plan).toBeHidden();
  // Coming back to the mode, the user meets what waits for them.
  await mode(page, 'Design').click();
  await mode(page, 'Assemble').click();
  await expect(plan).toBeVisible();
  expect(errors).toEqual([]);
});

test('the Checks tab says of the assembly what is checked, and what is not yet', async ({ page }) => {
  const { errors } = await openCar(page);
  await expect(checks(page).getByRole('listitem')).toHaveText([
    /Places\s*Every part has its place: 13 in all\s*Pass/,
    /Wheelbase\s*430\.00 mm between the wheels, as wheelbase says\s*Pass/,
    /Front track width\s*200\.00 mm between the wheels, as track_width says\s*Pass/,
    /Rear track width\s*200\.00 mm between the wheels, as track_width says\s*Pass/,
    /Ground clearance\s*20\.00 mm to the ground, and ride_height asks for at least 20\.00 mm\s*Pass/,
    /Take out Battery in Battery tray\s*Comes out upwards, with nothing else taken off\s*Show…\s*Pass/,
    /Collisions\s*No two placed parts run into each other\s*Clearance\s*mm\s*Pass/,
    /Touching\s*Without an overlap: .*Chassis and Motor mount.*Pass/,
    /Motion\s*No joint moves a part yet, so nothing was moved\s*Add a joint…\s*Not checked/,
    /Putting it together\s*A key reaches the screw\. Every part has a straight way in\.\s*Pass/,
    /Not checked yet\s*Gear mesh\s*Not checked/,
  ]);
  await mode(page, 'Design').click();
  await expect(checks(page)).toHaveCount(0);

  // A part that stands nowhere is named, with the way to place it.
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/racer'));
  await page.keyboard.press('Control+o');
  await expect(page.getByRole('banner')).toContainText('racer');
  await mode(page, 'Assemble').click();
  await expect(checks(page).getByRole('listitem').first()).toContainText('Without a place yet: Rear wing');
  await checks(page).getByRole('button', { name: 'Place…' }).click();
  await expect(project(page).getByRole('group', { name: 'New place' }).getByLabel('Part', { exact: true })).toHaveValue('rear_wing');
  await expect(inspector(page)).toContainText('Part, not placed yet');
  expect(errors).toEqual([]);
});

test('fits a small window, and speaks German (NF-19)', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 700 });
  const { errors } = await openCar(page);
  await page.getByRole('contentinfo', { name: 'Status' }).getByRole('button', { name: 'EN', exact: true }).click();
  const german = page.getByRole('toolbar', { name: 'Werkzeuge für die Baugruppe' });
  await expect(german.getByRole('button')).toHaveText(['Platzieren', 'Gelenk', 'Schnittstelle', 'Skelett', 'Hilfslinien', 'Kollision', 'Explosion']);
  await german.getByRole('button', { name: 'Explosion' }).click();
  await expect(canvas(page)).toHaveAttribute('data-apart', '1.00');
  const view = (await canvas(page).boundingBox())!;
  const menu = (await page.getByRole('button', { name: /^Ansicht: / }).boundingBox())!;
  const panel = page.getByRole('group', { name: 'Explosionsansicht' });
  for (const control of [...(await german.getByRole('button').all()), ...(await panel.locator('input, button').all())]) {
    const box = (await control.boundingBox())!;
    expect(box.x).toBeGreaterThanOrEqual(view.x);
    expect(box.x + box.width).toBeLessThanOrEqual(view.x + view.width);
    expect(box.x + box.width <= menu.x || box.y >= menu.y + menu.height).toBe(true);
  }
  // What is selected shows clear of the slider.
  await page.getByRole('complementary', { name: 'Projekt', exact: true }).getByRole('button', { name: /^Gens Ace/ }).click();
  const selection = (await page.getByRole('region', { name: 'Auswahl' }).boundingBox())!;
  const slide = (await panel.boundingBox())!;
  expect(selection.y).toBeGreaterThanOrEqual(slide.y + slide.height);
  await expect(page.getByRole('complementary', { name: 'Assistent', exact: true })).toContainText('Gekaufte Komponente');
  expect(errors).toEqual([]);
});
