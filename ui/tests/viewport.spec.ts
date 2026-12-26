import { readFileSync } from 'node:fs';
import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// The viewport draws each part's meshes as the core lists them (F-109,
// AD-05). The mocked core makes each part a box and serves its bytes the way
// the mesh:// scheme does.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
// Hidden too: without a project, the start page covers the view.
const canvas = (page: Page) => page.getByRole('main', { includeHidden: true }).locator('canvas');
const header = (page: Page) => page.getByRole('banner');

async function openGearbox(page: Page) {
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(header(page)).toContainText('gearbox');
}

/** Records each mesh the viewport asks the core for. */
async function recordLoads(page: Page) {
  await page.evaluate(() => {
    const mock = window.__acwMockCore;
    if (!mock) throw new Error('no mocked core');
    const loads: string[] = [];
    const original = mock.mesh.bind(mock);
    mock.mesh = (handle: string) => {
      loads.push(handle);
      return original(handle);
    };
    (window as unknown as { __loads: string[] }).__loads = loads;
  });
  return () => page.evaluate(() => [...(window as unknown as { __loads: string[] }).__loads]);
}

async function handles(page: Page) {
  const snapshot = await page.evaluate(() => window.__acwMockCore?.invoke('project_snapshot'));
  return snapshot?.slices.meshes.flatMap((m) => m.bodies.map((b) => b.handle)) ?? [];
}

test('an opened project shows its parts, and an edit and its undo replace their meshes', async ({ page }) => {
  const { errors, outside } = await open(page);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '0');
  const loads = await recordLoads(page);
  await openGearbox(page);
  // Two boxes of twelve triangles.
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  await expect(canvas(page)).toHaveAttribute('data-triangles', '24');
  const first = await handles(page);
  expect((await loads()).sort()).toEqual([...first].sort());

  const expression = panel(page).getByRole('textbox', { name: 'Expression of base_t' });
  await expression.fill('6 mm');
  await expression.press('Enter');
  await expect.poll(() => handles(page)).not.toEqual(first);
  const edited = await handles(page);
  // Only the motor mount changed; the gear's mesh is the one already drawn.
  expect(edited[1]).toBe(first[1]);
  await expect.poll(loads).toContain(edited[0]);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');

  await header(page).getByRole('button', { name: 'Undo' }).click();
  await expect.poll(() => handles(page)).toEqual(first);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  // The mesh before the edit was kept: undo loads nothing again.
  expect((await loads()).filter((h) => h === first[0])).toHaveLength(1);
  await expect(page.getByRole('status', { name: 'View status' })).toHaveCount(0);

  await page.keyboard.press('Control+K');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('Close project');
  await page.keyboard.press('Enter');
  await expect(header(page)).toContainText('No project open');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '0');
  expect(errors).toEqual([]);
  expect(outside).toEqual([]);
});

test('a mesh that does not load is named with why, and the rest still shows', async ({ page }) => {
  await open(page);
  await page.evaluate(() => {
    const mock = window.__acwMockCore;
    if (!mock) throw new Error('no mocked core');
    const original = mock.mesh.bind(mock);
    let first = true;
    mock.mesh = (handle: string) => {
      if (first) {
        first = false;
        return Promise.reject(new Error('404 no such mesh'));
      }
      return original(handle);
    };
  });
  await openGearbox(page);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
  await expect(page.getByRole('status', { name: 'View status' })).toHaveText(
    'Not shown, Motor mount: 404 no such mesh',
  );
});

/**
 * How dark the darkest pixel within 3 pixels of the model's point `at` is,
 * beside what most of them show: 0 without a line there, up to 255.
 */
async function lineAt(page: Page, at: [number, number, number]): Promise<number> {
  const [x, y] = await page.evaluate((p) => window.__acwScene?.screenPoint(p) ?? [0, 0], at);
  const box = (await canvas(page).boundingBox())!;
  const shot = await page.screenshot({ clip: { x: Math.round(box.x + x) - 3, y: Math.round(box.y + y) - 3, width: 7, height: 7 } });
  return page.evaluate(async (png) => {
    const image = await createImageBitmap(new Blob([Uint8Array.from(atob(png), (c) => c.charCodeAt(0))]));
    const context = new OffscreenCanvas(image.width, image.height).getContext('2d')!;
    context.drawImage(image, 0, 0);
    const { data } = context.getImageData(0, 0, image.width, image.height);
    const greys = Array.from({ length: data.length / 4 }, (_, i) => (data[4 * i]! + data[4 * i + 1]! + data[4 * i + 2]!) / 3).sort((a, b) => a - b);
    return greys[Math.floor(greys.length / 2)]! - greys[0]!;
  }, shot.toString('base64'));
}

test('the borders of a rounding are lighter than sharp edges, and the view menu hides them', async ({ page }) => {
  const { errors } = await open(page);
  // The mocked core has only boxes, so it serves a plate the real worker made:
  // 60 x 40 x 6 mm, with corners of 5 mm and a rounded edge around its top.
  const plate = readFileSync(new URL('../src/lib/viewport/fixtures/rounded-plate.bin', import.meta.url)).toString('base64');
  await page.evaluate((bytes) => {
    const mock = window.__acwMockCore;
    if (!mock) throw new Error('no mocked core');
    mock.mesh = () => Promise.resolve(Uint8Array.from(atob(bytes), (c) => c.charCodeAt(0)).buffer);
  }, plate);
  await openGearbox(page);
  await panel(page).getByRole('button', { name: 'Show only Motor mount' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');

  // Where the front runs into its round corner, and the foot of that corner.
  const smooth: [number, number, number] = [25, -20, 2];
  const sharp: [number, number, number] = [25 + 5 * Math.SQRT1_2, -15 - 5 * Math.SQRT1_2, 0];
  const at = (point: [number, number, number]) => () => lineAt(page, point);
  const pick = () =>
    page.evaluate((p) => {
      const [x, y] = window.__acwScene?.screenPoint(p) ?? [0, 0];
      return window.__acwScene?.pickEdgeOrFace(x!, y!) ?? null;
    }, smooth);
  const choose = async (how: string) => {
    await page.getByRole('button', { name: /^View: / }).click();
    await page.getByRole('menuitemradio', { name: how, exact: true }).click();
  };
  const edge = await lineAt(page, sharp);
  expect(edge).toBeGreaterThan(60);
  await expect(canvas(page)).toHaveAttribute('data-smooth-lines', 'lighter');
  const lighter = await lineAt(page, smooth);
  expect(lighter).toBeGreaterThan(10);
  expect(lighter).toBeLessThan(edge / 2);
  expect(await pick()).toHaveProperty('faces');

  await choose('Hidden');
  await expect.poll(at(smooth)).toBeLessThan(5);
  expect(await lineAt(page, sharp)).toBe(edge);
  // The line is no longer there to click, but its faces are.
  expect(await pick()).toHaveProperty('face');

  await choose('Like sharp edges');
  await expect.poll(at(smooth)).toBeGreaterThan(60);

  // From the palette too, without the menu.
  await page.keyboard.press('Control+K');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('smooth faces: Lighter');
  await page.keyboard.press('Enter');
  await expect(canvas(page)).toHaveAttribute('data-smooth-lines', 'lighter');
  await expect.poll(at(smooth)).toBe(lighter);

  // The mark of a picked edge lies over its line, however light that is.
  await page.evaluate((p) => {
    const scene = window.__acwScene!;
    const hit = scene.pickEdgeOrFace(...scene.screenPoint(p));
    if (!hit || !('faces' in hit)) throw new Error('no edge there');
    scene.setSelected([], [{ body: hit.body, a: [hit.faces[0]], b: [hit.faces[1]] }]);
  }, smooth);
  await expect.poll(at(smooth)).not.toBe(lighter);
  const marked = await lineAt(page, smooth);
  await choose('Hidden');
  await expect(canvas(page)).toHaveAttribute('data-smooth-lines', 'hidden');
  expect(await lineAt(page, smooth)).toBe(marked);
  expect(errors).toEqual([]);
});

test('the section view cuts the model along an axis, and transparency shows what is behind', async ({ page }) => {
  const { errors } = await open(page);
  const section = page.getByRole('button', { name: 'Section view' });
  const transparency = page.getByRole('button', { name: 'Transparency' });
  // Nothing to cut without a model.
  await expect(section).toBeDisabled();
  await openGearbox(page);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');

  // The cut starts across Z, through the middle of the model: 0 to 8 mm.
  await section.click();
  await expect(section).toHaveAttribute('aria-pressed', 'true');
  await expect(canvas(page)).toHaveAttribute('data-section', 'z:4.00');
  const panel = page.getByRole('group', { name: 'Section' });
  await panel.getByRole('radio', { name: 'X' }).check();
  // The mount is 0 to 60 mm, the gear 70 to 110 mm.
  await expect(canvas(page)).toHaveAttribute('data-section', 'x:55.00');
  const at = panel.getByRole('slider', { name: 'Cut at' });
  await expect(at).toHaveAttribute('min', '0');
  await expect(at).toHaveAttribute('max', '110');
  await at.fill('30');
  await expect(canvas(page)).toHaveAttribute('data-section', 'x:30.00');
  await expect(panel).toContainText('30.00 mm');
  // Another axis keeps the cut's share of the model: 30 of 110 mm is -9.10 of -20 to 20 mm.
  await panel.getByRole('radio', { name: 'Y' }).check();
  await expect(canvas(page)).toHaveAttribute('data-section', 'y:-9.10');
  await panel.getByRole('radio', { name: 'X' }).check();
  await expect(canvas(page)).toHaveAttribute('data-section', 'x:30.00');
  // A focused slider or radio takes no letters, so the view keys work there.
  await at.focus();
  await page.keyboard.press('t');
  await expect(canvas(page)).toHaveAttribute('data-transparent', 'true');
  await page.keyboard.press('t');
  await expect(canvas(page)).toHaveAttribute('data-transparent', 'false');

  // An edit keeps the cut where it was.
  const expression = page
    .getByRole('complementary', { name: 'Project', exact: true })
    .getByRole('textbox', { name: 'Expression of base_t' });
  const before = await handles(page);
  await expression.fill('6 mm');
  await expression.press('Enter');
  await expect.poll(() => handles(page)).not.toEqual(before);
  await expect(canvas(page)).toHaveAttribute('data-section', 'x:30.00');

  // The keys switch both views.
  await page.getByRole('main').click({ position: { x: 600, y: 300 } });
  await page.keyboard.press('s');
  await expect(section).toHaveAttribute('aria-pressed', 'false');
  await expect(canvas(page)).not.toHaveAttribute('data-section', /./);
  await expect(panel).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-transparent', 'false');
  await page.keyboard.press('t');
  await expect(transparency).toHaveAttribute('aria-pressed', 'true');
  await expect(canvas(page)).toHaveAttribute('data-transparent', 'true');
  await transparency.click();
  await expect(canvas(page)).toHaveAttribute('data-transparent', 'false');

  // Closing the project ends the cut.
  await section.click();
  await page.keyboard.press('Control+K');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('Close project');
  await page.keyboard.press('Enter');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '0');
  await expect(canvas(page)).not.toHaveAttribute('data-section', /./);
  await expect(page.getByRole('button', { name: 'Section view', includeHidden: true })).toBeDisabled();
  expect(errors).toEqual([]);
});

/** Clicks the canvas where the model's point `at`, in mm, shows. */
async function clickAt(page: Page, at: [number, number, number]) {
  const point = await page.evaluate((p) => window.__acwScene?.screenPoint(p), at);
  if (!point) throw new Error('no scene');
  await canvas(page).click({ position: { x: point[0], y: point[1] } });
}

test('measure picks faces and shows what the core measured on them', async ({ page }) => {
  const { errors } = await open(page);
  const tool = page.getByRole('button', { name: 'Measure' });
  await expect(tool).toBeDisabled();
  await openGearbox(page);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  await tool.click();
  await expect(tool).toHaveAttribute('aria-pressed', 'true');
  const panel = page.getByRole('region', { name: 'Measurements' });
  await expect(panel).toContainText('Click a face or an edge to measure it');

  // The motor mount is 60 × 40 × 4 mm, at x 0 to 60; the gear 40 × 40 × 8 mm, at x 70 to 110.
  await clickAt(page, [30, 0, 4]);
  await expect(canvas(page)).toHaveAttribute('data-picked', '1');
  await expect(panel).toContainText('Motor mount: base.end');
  await expect(panel.getByRole('status')).toHaveText('Area: 2400.00 mm²');
  const asked = await page.evaluate(
    () => window.__acwMockCore?.calls.filter((c) => c.command === 'read_call').map((c) => c.args) ?? [],
  );
  expect(asked).toEqual([
    { tool: 'measure', input: { part: 'motor_mount', what: 'radius', refs: [{ face: 'base.end' }] } },
    { tool: 'measure', input: { part: 'motor_mount', what: 'area', refs: [{ face: 'base.end' }] } },
  ]);

  // Turning the view, or another button, picks nothing.
  const [x, y] = (await page.evaluate(() => window.__acwScene?.screenPoint([30, 0, 4]))) ?? [0, 0];
  const box = await canvas(page).boundingBox();
  if (!box) throw new Error('no canvas box');
  await page.mouse.move(box.x + x, box.y + y);
  await page.mouse.down();
  await page.mouse.move(box.x + x + 40, box.y + y + 10, { steps: 5 });
  await page.mouse.up();
  await canvas(page).click({ position: { x, y }, button: 'right' });
  await canvas(page).click({ position: { x, y }, button: 'middle' });
  await expect(canvas(page)).toHaveAttribute('data-picked', '1');
  await page.getByRole('button', { name: 'Fit view' }).click();

  // A second face of the part: the distance and angle between them.
  await clickAt(page, [30, -20, 2]);
  await expect(panel).toContainText('Motor mount: base.side[front]');
  await expect(panel.getByRole('status').getByRole('listitem')).toHaveText(['Shortest distance: 0.00 mm', 'Angle: 90.00°']);

  // A third pick starts again.
  await clickAt(page, [90, 0, 8]);
  await expect(canvas(page)).toHaveAttribute('data-picked', '1');
  await expect(panel.getByRole('status')).toHaveText('Area: 1600.00 mm²');

  // A pick follows its face through an edit of the part.
  await panel.getByRole('button', { name: 'Clear' }).click();
  await expect(canvas(page)).toHaveAttribute('data-picked', '0');
  await clickAt(page, [30, 0, 4]);
  const expression = page
    .getByRole('complementary', { name: 'Project', exact: true })
    .getByRole('textbox', { name: 'Expression of base_t' });
  const before = await handles(page);
  await expression.fill('6 mm');
  await expression.press('Enter');
  await expect.poll(() => handles(page)).not.toEqual(before);
  await expect(canvas(page)).toHaveAttribute('data-picked', '1');
  await expect(panel).toContainText('Motor mount: base.end');

  // M leaves measuring, and the picks go with it.
  await page.getByRole('main').click({ position: { x: 600, y: 120 } });
  await page.keyboard.press('m');
  await expect(tool).toHaveAttribute('aria-pressed', 'false');
  await expect(panel).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-picked', '0');
  expect(errors).toEqual([]);
});

test('standard parts show beside the body in their own colour, and a click names their faces', async ({ page }) => {
  const { errors } = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/axle'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(header(page)).toContainText('axle');
  // The plate, and the bearing that stands on it (F-401).
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  await expect(canvas(page)).toHaveAttribute('data-standard-parts', '1');

  // The plate is 60 × 40 × 8 mm; the mocked bearing is a box 6 mm high in its middle.
  await clickAt(page, [30, 0, 14]);
  const selection = page.getByRole('region', { name: 'Selection' });
  await expect(selection.getByRole('listitem')).toHaveText(['Axle plate: wheel_bearing[c].top']);
  await expect(canvas(page)).toHaveAttribute('data-marked', '1');
  expect(errors).toEqual([]);
});

test('the view tools speak German', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await page.getByRole('contentinfo', { name: 'Status' }).getByRole('button', { name: 'EN', exact: true }).click();
  await page.getByRole('button', { name: 'Schnittansicht' }).click();
  const panel = page.getByRole('group', { name: 'Schnitt' });
  await expect(panel.getByRole('radiogroup', { name: 'Schnittachse' })).toBeVisible();
  await expect(panel.getByRole('slider', { name: 'Schnitt bei' })).toHaveAttribute('aria-valuetext', '4.00 mm');
  await expect(page.getByRole('button', { name: 'Transparenz' })).toBeVisible();
});

test('a click selects a face or an edge as a named reference, and a part from the tree', async ({ page }) => {
  const { errors } = await open(page);
  await openGearbox(page);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  await expect(page.getByRole('button', { name: 'Select', exact: true })).toHaveAttribute('aria-pressed', 'true');
  const selection = page.getByRole('region', { name: 'Selection' });

  // The motor mount is 60 × 40 × 4 mm, at x 0 to 60.
  await clickAt(page, [30, 0, 4]);
  await expect(selection.getByRole('listitem')).toHaveText(['Motor mount: base.end']);
  await expect(canvas(page)).toHaveAttribute('data-marked', '1');
  const sent = await page.evaluate(
    () => window.__acwMockCore?.calls.filter((c) => c.command === 'selection_set').map((c) => c.args) ?? [],
  );
  expect(sent).toEqual([{ target: { face: { handle: expect.stringMatching(/^[0-9a-f]{64}$/), face: 1, part: 'motor_mount' } }, add: false }]);

  // Shift adds; the core names each. Beside the middle, which the size of the picked top covers (F-107).
  await canvas(page).click({
    position: await page.evaluate(() => {
      const [x, y] = window.__acwScene?.screenPoint([50, -20, 2]) ?? [0, 0];
      return { x, y };
    }),
    modifiers: ['Shift'],
  });
  await expect(selection.getByRole('listitem')).toHaveText(['Motor mount: base.end', 'Motor mount: base.side[front]']);
  await expect(canvas(page)).toHaveAttribute('data-marked', '2');

  // On an edge, the edge: it lies between the top and the front.
  await clickAt(page, [50, -20, 4]);
  await expect(selection.getByRole('listitem')).toHaveText([
    'Motor mount: the edge between base.end and base.side[front]',
  ]);

  // The names outlive an edit of the part.
  const expression = page
    .getByRole('complementary', { name: 'Project', exact: true })
    .getByRole('textbox', { name: 'Expression of base_t' });
  const before = await handles(page);
  await expression.fill('6 mm');
  await expression.press('Enter');
  await expect.poll(() => handles(page)).not.toEqual(before);
  await expect(selection.getByRole('listitem')).toHaveText([
    'Motor mount: the edge between base.end and base.side[front]',
  ]);
  await expect(canvas(page)).toHaveAttribute('data-marked', '1');

  // A part from the tree; Escape clears; a click beside the model too.
  const partButton = page.getByRole('button', { name: 'Spur gear', exact: true });
  await partButton.click();
  await expect(selection.getByRole('listitem')).toHaveText(['Spur gear (the whole part)']);
  await expect(partButton).toHaveAttribute('aria-pressed', 'true');
  await page.getByRole('main').click({ position: { x: 600, y: 120 } });
  await expect(selection).toHaveCount(0);
  await clickAt(page, [30, 0, 6]);
  await expect(selection.getByRole('listitem')).toHaveText(['Motor mount: base.end']);
  await page.keyboard.press('Escape');
  await expect(selection).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-marked', '0');

  // Measuring hides the selection, and Escape leaves the hidden one alone;
  // Select brings it back.
  await clickAt(page, [30, 0, 6]);
  await page.getByRole('button', { name: 'Measure' }).click();
  await expect(selection).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-marked', '0');
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: 'Select', exact: true }).click();
  await expect(canvas(page)).toHaveAttribute('data-marked', '1');
  await expect(selection.getByRole('listitem')).toHaveText(['Motor mount: base.end']);

  // Escape in a text field, or with a dialog open, is theirs.
  await expression.focus();
  await page.keyboard.press('Escape');
  await page.keyboard.press('Control+,');
  await expect(page.getByRole('dialog')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(selection.getByRole('listitem')).toHaveText(['Motor mount: base.end']);
  expect(errors).toEqual([]);
});

test('an edge behind a face cannot be picked through it', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  // The mount's bottom back edge lies behind the 4 mm plate, seen from above.
  await clickAt(page, [30, 20, 0]);
  const selection = page.getByRole('region', { name: 'Selection' });
  await expect(selection.getByRole('listitem')).toHaveCount(1);
  await expect(selection).not.toContainText('base.start');
});

test('with a project open, every button runs an action the palette lists (NF-20)', async ({ page }) => {
  await open(page);
  await openGearbox(page);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  const actionsOf = async () => {
    const buttons = page.getByRole('button');
    const count = await buttons.count();
    const ids: string[] = [];
    for (let i = 0; i < count; i += 1) {
      const id = await buttons.nth(i).getAttribute('data-action');
      expect(id, (await buttons.nth(i).textContent()) ?? '').not.toBeNull();
      ids.push(id ?? '');
    }
    return ids;
  };
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  const listedNow = async () => {
    await page.keyboard.press('Control+K');
    const ids = await palette.getByRole('option').evaluateAll((nodes) => nodes.map((n) => n.getAttribute('data-action-id') ?? ''));
    await page.keyboard.press('Escape');
    await expect(palette).toHaveCount(0);
    return ids;
  };
  // The selection's and the measure panel's buttons show only with something picked, and its sizes not while measuring.
  await clickAt(page, [30, 0, 4]);
  await expect(page.locator('[data-action="size.edit.base.distance_mm"]')).toBeVisible();
  const shown = new Set(await actionsOf());
  const listed = new Set(await listedNow());
  await page.getByRole('button', { name: 'Measure' }).click();
  await clickAt(page, [30, 0, 4]);
  for (const id of await actionsOf()) shown.add(id);
  expect(shown).toContain('selection.part.motor_mount');
  expect(shown).toContain('measure.clear');

  for (const id of await listedNow()) listed.add(id);
  const notListed = new Set(['settings.close', 'palette.toggle', 'language.toggle']);
  // "Why?" of a check that passes is left out too (F-208): a car of thirty parts has hundreds.
  const passes = (id: string) => id.startsWith('checks.why.');
  for (const id of shown) {
    expect(listed.has(id) || notListed.has(id) || passes(id), id).toBe(true);
  }
});
