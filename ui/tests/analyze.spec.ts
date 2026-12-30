import { expect, test, type Page, type TestInfo } from '@playwright/test';
import { expectReason, open } from './app';

// Analyze mode (spec section 7, "Modes"; F-600, F-608): the mass, the centre
// of mass, the overhang map and Compare, each for one part and for a
// project of several, with what each value assumes and how exact it is. No
// model is connected in these tests but where a change of the assistant
// waits. The mocked project `buggy` is a car of ten parts at thirteen places.

const project = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const side = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const bar = (page: Page) => page.getByRole('toolbar', { name: 'Analyze tools' });
const tool = (page: Page, name: string) => bar(page).getByRole('button', { name, exact: true });
const tab = (page: Page, name: string) => side(page).getByRole('tab', { name, exact: true });
const mode = (page: Page, name: string) => page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name });
const row = (page: Page, id: string) => project(page).locator(`[data-analyze-part="${id}"]`);
const all = (page: Page) => project(page).locator('[data-action="analyze.all"]');
const results = (page: Page) => side(page).locator('[data-results]');
const card = (page: Page, name: string) => results(page).getByRole('region', { name, exact: true });
const line = (page: Page, label: string) => results(page).locator('dl > div').filter({ has: page.locator('dt').getByText(label, { exact: true }) }).locator('dd');
const legend = (page: Page) => page.getByRole('region', { name: 'What the colours mean' });
const cells = (page: Page, label: string) =>
  results(page).getByRole('row').filter({ has: page.getByRole('rowheader', { name: label, exact: true }) }).getByRole('cell');

async function openProject(page: Page, name = 'buggy') {
  const opened = await open(page);
  // No assistant: every tool here works without one.
  await page.evaluate((folder) => {
    window.__acwMockCore?.connectModel(null);
    window.__acwMockCore?.pickFolder(folder);
  }, `/projects/${name}`);
  await project(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText(name);
  await page.keyboard.press('Control+4');
  await expect(bar(page)).toBeVisible();
  return opened;
}

const marks = (page: Page) => page.evaluate(() => window.__acwScene!.marksShown);
const boxes = (page: Page) => page.evaluate(() => window.__acwScene!.boxes());
const picture = (page: Page, info: TestInfo, name: string) => page.screenshot({ path: info.outputPath(`${name.replaceAll(/[, ]+/g, '-')}.png`) });

/** The angles of the leaning faces, from the vertical: below zero one leans in. */
const LEANING = [-20, 0, 10, 25, 45, 50, 70, 85, 90];

/**
 * Gives `part` a shape of leaning faces beside each other along X, each 20 mm
 * wide and 20 mm long, from 5 mm over the plate, and one that lies on the
 * plate. The mocked core's own shapes are boxes, which lean nowhere.
 */
async function drawLeaning(page: Page, part: string) {
  await page.evaluate(
    ({ part, angles }) => {
      const positions: number[] = [];
      const normals: number[] = [];
      const triangles: number[] = [];
      const starts = [0];
      const quad = (corners: number[][], normal: number[]) => {
        const base = positions.length / 3;
        for (const corner of corners) {
          positions.push(...corner);
          normals.push(...normal);
        }
        triangles.push(base, base + 1, base + 2, base, base + 2, base + 3);
        starts.push(triangles.length / 3);
      };
      angles.forEach((degrees, i) => {
        const [sin, cos] = [Math.sin((degrees * Math.PI) / 180), Math.cos((degrees * Math.PI) / 180)];
        const [x, y, z] = [24 * i - 108, 0, 5];
        quad([[x, y, z], [x + 20, y, z], [x + 20, y - 20 * sin, z + 20 * cos], [x, y - 20 * sin, z + 20 * cos]], [0, -cos, -sin]);
      });
      quad([[-108, 0, 0], [-108, 20, 0], [-88, 20, 0], [-88, 0, 0]], [0, 0, -1]);
      const head = new Uint32Array([0, 2, positions.length / 3, triangles.length / 3, starts.length - 1, 0, 0, 0]);
      new Uint8Array(head.buffer).set([65, 67, 87, 77]);
      const pieces = [head, new Float32Array(positions), new Float32Array(normals), new Uint32Array(triangles), new Uint32Array(starts), new Uint32Array([0])];
      const bytes = new Uint8Array(pieces.reduce((sum, piece) => sum + piece.byteLength, 0));
      let at = 0;
      for (const piece of pieces) {
        bytes.set(new Uint8Array(piece.buffer), at);
        at += piece.byteLength;
      }
      window.__acwMockCore!.drawAs(part, bytes.buffer, starts.slice(1).map((_, i) => `face_${i}`));
    },
    { part, angles: LEANING },
  );
}

/** The middle of the leaning face `i`. */
const middleOf = (i: number): [number, number, number] => {
  const lean = (LEANING[i]! * Math.PI) / 180;
  return [24 * i - 98, -10 * Math.sin(lean), 5 + 10 * Math.cos(lean)];
};

/** The colours the canvas shows at these points of the model, from 0 to 255. */
async function colorsAt(page: Page, points: [number, number, number][]): Promise<number[][]> {
  const shot = (await canvas(page).screenshot()).toString('base64');
  return page.evaluate(
    async ({ shot, points }) => {
      const bytes = Uint8Array.from(atob(shot), (c) => c.charCodeAt(0));
      const image = await createImageBitmap(new Blob([bytes], { type: 'image/png' }));
      const paper = new OffscreenCanvas(image.width, image.height).getContext('2d')!;
      paper.drawImage(image, 0, 0);
      return points.map((point) => {
        const [x, y] = window.__acwScene!.screenPoint(point);
        return [...paper.getImageData(Math.round(x), Math.round(y), 1, 1).data.slice(0, 3)];
      });
    },
    { shot, points },
  );
}

/** The colours of the legend, from what does not lean out to the last step. */
const legendColors = (page: Page) =>
  legend(page).evaluate((panel) =>
    [panel.querySelector('.swatch')!, ...panel.querySelectorAll('.scale li')].map((one) => getComputedStyle(one).backgroundColor.match(/\d+/g)!.slice(0, 3).map(Number)),
  );

/** Which colour of the legend `seen` is, give or take the shade a face has. */
function stepOf(seen: number[], colors: number[][]): number {
  const linear = (v: number) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4);
  const far = colors.map((color) => {
    const [a, b] = [seen.map(linear), color.map(linear)];
    const shade = Math.min(1, Math.max(0.78, a.reduce((sum, v, i) => sum + v * b[i]!, 0) / b.reduce((sum, v) => sum + v * v, 0)));
    return Math.hypot(...a.map((v, i) => v - shade * b[i]!));
  });
  const nearest = far.indexOf(Math.min(...far));
  expect(far[nearest], `${seen.join()} is a colour of the legend`).toBeLessThan(0.02);
  return nearest;
}

for (const colorScheme of ['light', 'dark'] as const) {
  test.describe(`in the ${colorScheme} theme`, () => {
    test.use({ colorScheme });

    test('the mass is given for all parts with their sum, and for one (F-600, F-608)', async ({ page }, info) => {
      const { errors, outside } = await openProject(page);
      await expect(tab(page, 'Results')).toHaveAttribute('aria-selected', 'true');
      await expect(tool(page, 'Mass')).toHaveAttribute('aria-pressed', 'true');
      await expect(all(page)).toHaveAttribute('aria-pressed', 'true');
      const sum = await all(page).locator('.value').innerText();
      expect(sum).toMatch(/^≈ \d+\.\d g$/);
      await expect(card(page, 'Result')).toContainText(`All parts together ${sum}`);
      await expect(line(page, 'Printed pieces')).toHaveText('13');
      await expect(line(page, 'Material')).toHaveText('PLA, 1.24 g/cm³');
      await expect(line(page, 'Infill')).toHaveText('15 %');
      await expect(results(page)).toContainText('within about ±15 % of it');
      await expect(results(page)).toContainText('Balance weighs everything, with screws');
      await expect(project(page).locator('[data-analyze-part]')).toHaveCount(10);
      await expect(row(page, 'wheel')).toContainText('× 4');
      await picture(page, info, `mass, ${colorScheme}`);

      await row(page, 'wheel').getByRole('button').click();
      await expect(results(page).getByRole('heading', { name: 'Mass' })).toBeVisible();
      await expect(line(page, 'All 4 pieces')).toHaveText(await row(page, 'wheel').locator('.value').innerText());
      await expect(canvas(page)).toHaveAttribute('data-shows', 'part:wheel');
      await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
      await all(page).click();
      await expect(canvas(page)).toHaveAttribute('data-shows', 'all');
      expect(errors).toEqual([]);
      expect(outside).toEqual([]);
    });

    test('the centre of mass has a marker, of all parts where they stand and of one part (F-600)', async ({ page }, info) => {
      const { errors } = await openProject(page);
      await expect(canvas(page)).toHaveAttribute('data-bodies', '15');
      expect((await marks(page)).centre).toBeNull();
      await tool(page, 'Centre of mass').click();
      await expect.poll(async () => (await marks(page)).centre?.label).toBe('Centre of mass');
      const at = (await marks(page)).centre!.at;
      for (const [i, axis] of ['X', 'Y', 'Z'].entries()) {
        await expect(line(page, axis)).toHaveText(`${(Math.abs(at[i]!) < 0.05 ? 0 : at[i]!).toFixed(1)} mm`);
      }
      await expect(line(page, 'Measured from')).toHaveText("The project's origin, parts where they stand");
      await expect(results(page)).toContainText('moves the real centre towards itself');
      await picture(page, info, `centre of mass, ${colorScheme}`);

      await row(page, 'nose').getByRole('button').click();
      await expect(line(page, 'Measured from')).toHaveText("The part's own origin, as modeled");
      // A box balances in its middle.
      const [box] = await boxes(page);
      await expect.poll(async () => (await marks(page)).centre?.at).toEqual([0, 1, 2].map((i) => (box!.min[i]! + box!.max[i]!) / 2));
      await tool(page, 'Mass').click();
      await expect.poll(async () => (await marks(page)).centre).toBeNull();
      expect(errors).toEqual([]);
    });

    test('the overhang map colours each face by how far it leans, and the legend says what it means (F-600)', async ({ page }, info) => {
      const { errors } = await openProject(page, 'gearbox');
      await drawLeaning(page, 'motor_mount');
      await row(page, 'motor_mount').getByRole('button').click();
      await tool(page, 'Overhang map').click();
      await expect(legend(page)).toBeVisible();
      await expect(legend(page).getByRole('listitem')).toHaveText([
        '0 to 15°: prints without support',
        '15 to 30°: prints without support',
        '30 to 45°: prints without support',
        '45 to 60°: needs support',
        '60 to 75°: needs support',
        '75 to 90°: needs support',
      ]);
      await expect(line(page, 'Limit')).toHaveText('45° from the vertical');
      expect((await marks(page)).up).toMatchObject({ way: [0, 0, 1], label: 'Up as it prints' });
      const colors = await legendColors(page);

      // From the front, the faces up to 60 degrees; from below, the steep ones and the one on the plate.
      await canvas(page).focus();
      await page.keyboard.press('1');
      await expect(page.getByRole('main').locator('[data-action="view.menu"], button').filter({ hasText: 'View: Front' })).toBeVisible();
      const flat = [0, 1, 2, 3, 4, 5];
      await expect.poll(async () => (await colorsAt(page, flat.map(middleOf))).map((seen) => stepOf(seen, colors))).toEqual([0, 0, 1, 2, 3, 4]);
      await picture(page, info, `overhang map from the front, ${colorScheme}`);
      await page.keyboard.press('5');
      const steep = [6, 7, 8];
      await expect
        .poll(async () => (await colorsAt(page, [...steep.map(middleOf), [-98, 10, 0]])).map((seen) => stepOf(seen, colors)))
        .toEqual([5, 6, 6, 0]);
      await picture(page, info, `overhang map from below, ${colorScheme}`);

      // With another tool the parts have their own colours again, and there is no legend.
      await tool(page, 'Mass').click();
      await expect(legend(page)).toHaveCount(0);
      await expect((await marks(page)).up).toBeNull();
      expect(errors).toEqual([]);
    });

    test('Compare lays two parts side by side with their size, mass and checks', async ({ page }, info) => {
      const { errors } = await openProject(page);
      await page.evaluate(() =>
        window.__acwMockCore?.checkAs('nose', [{ check: 'overhang', status: 'warn', faces: ['body.side[top]'], label: '', detail: '', angle_deg: 62, limit_deg: 45 } as never]),
      );
      await tool(page, 'Compare').click();
      await expect(side(page)).toContainText('Click two parts to see them side by side.');
      await row(page, 'wheel').getByRole('button').click();
      await expect(canvas(page)).toHaveAttribute('data-shows', 'part:wheel');
      await expect(results(page)).toContainText('Pick a second part, here or in the list on the left.');
      await row(page, 'nose').getByRole('button').click();
      await expect(canvas(page)).toHaveAttribute('data-shows', 'pair:wheel+nose');
      await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
      await expect(row(page, 'wheel').locator('.value')).toHaveText('First');
      await expect(row(page, 'nose').locator('.value')).toHaveText('Second');

      // They stand clear of each other, each with its name.
      const [wheel, nose] = await boxes(page);
      expect(nose!.min[0]! - wheel!.max[0]!).toBeGreaterThanOrEqual(10);
      expect(nose!.min[2]!).toBeCloseTo(wheel!.min[2]!, 6);
      expect((await marks(page)).tags.map((one) => one.label)).toEqual(['Wheel', 'Nose']);

      await expect(results(page).getByRole('columnheader')).toHaveText(['Wheel', 'Nose']);
      await expect(cells(page, 'Size')).toHaveText([/^\d+\.\d\d × .* mm$/, /^\d+\.\d\d × .* mm$/]);
      await expect(cells(page, 'Mass')).toHaveText([/^≈ [\d.]+ g$/, /^≈ [\d.]+ g$/]);
      await expect(cells(page, 'Overhangs')).toHaveText(['Pass', 'Overhang 62°']);
      await expect(cells(page, 'Overhangs').nth(1)).toHaveAttribute('data-status', 'warn');
      await expect(results(page)).toContainText('Side by side as modeled, not where they stand');
      await picture(page, info, `two parts, ${colorScheme}`);

      // The pickers do the same as the rows, and picking the other side's part swaps the two.
      await results(page).getByLabel('Second').selectOption('wheel');
      await expect(results(page).getByRole('columnheader')).toHaveText(['Nose', 'Wheel']);
      await expect(canvas(page)).toHaveAttribute('data-shows', 'pair:nose+wheel');
      await results(page).getByLabel('First').selectOption('chassis');
      await expect(results(page).getByRole('columnheader')).toHaveText(['Chassis', 'Wheel']);
      expect(errors).toEqual([]);
    });
  });
}

/** Lets the assistant make `calls`, and answers with its card, where the change waits for the user. */
async function build(page: Page, calls: [tool: string, input: object][]) {
  await page.evaluate((calls) => {
    const core = window.__acwMockCore!;
    core.connectModel('Mock model');
    const call = { state: 'ok' as const, code: null, detail: null };
    core.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input: { steps: ['Change the nose'], assertions: [{ id: 'one', kind: 'bodies', part: 'nose', min: 1, max: 1 }] }, ...call }] });
    core.scriptReply({ pieces: ['Building.'], calls: calls.map(([tool, input], i) => ({ id: `c${i}`, tool, input, ...call })) });
    core.scriptReply({ pieces: ['Built.'] });
  }, calls);
  await expect(canvas(page)).toHaveAttribute('data-shows', 'all');
  await tab(page, 'Assistant').click();
  await side(page).getByRole('textbox', { name: 'Message to the assistant' }).fill('Change the nose');
  await page.keyboard.press('Enter');
  await side(page).getByRole('region', { name: 'Plan from the assistant' }).getByRole('button', { name: 'Approve' }).click();
  const decide = side(page).getByRole('group', { name: "The assistant's change" });
  await expect(decide).toBeVisible();
  return decide;
}

const LONGER: [string, object] = ['set_feature', { part: 'nose', id: 'body', set: { distance_mm: 55 } }];

test('a new material opens Compare too, though it changes no shape (F-205)', async ({ page }) => {
  const { errors } = await openProject(page);
  await build(page, [['set_target', { part: 'nose', material: 'petg' }]]);
  await expect(mode(page, 'Analyze')).toHaveAttribute('aria-pressed', 'true');
  await expect(canvas(page)).toHaveAttribute('data-shows', 'change:nose');
  await tab(page, 'Results').click();
  await expect(results(page).getByRole('columnheader')).toHaveText(['Before', 'After']);
  await expect(results(page).getByRole('row').filter({ hasText: 'Material' })).toHaveAttribute('data-differs', 'true');
  await expect(results(page).getByRole('row').filter({ hasText: 'Size' })).toHaveAttribute('data-differs', 'false');
  expect(errors).toEqual([]);
});

test('a change that also moves parts shows in Assemble mode, where both can be seen (F-111, F-205)', async ({ page }) => {
  const { errors } = await openProject(page);
  await build(page, [LONGER, ['set_parameter', { name: 'wheelbase', value: '500 mm' }]]);
  await expect(mode(page, 'Assemble')).toHaveAttribute('aria-pressed', 'true');
  // This is decided once: back in Analyze, Compare has what it can show.
  await mode(page, 'Analyze').click();
  await tool(page, 'Compare').click();
  await expect(canvas(page)).toHaveAttribute('data-shows', 'change:nose');
  await expect(mode(page, 'Analyze')).toHaveAttribute('aria-pressed', 'true');
  expect(errors).toEqual([]);
});

test('a change that waits shows before and after, side by side, until it is decided', async ({ page }, info) => {
  const { errors } = await openProject(page);
  const decide = await build(page, [LONGER]);

  // The mode stays, and shows the change with the assistant's card beside it.
  await expect(mode(page, 'Analyze')).toHaveAttribute('aria-pressed', 'true');
  await expect(tool(page, 'Compare')).toHaveAttribute('aria-pressed', 'true');
  await expect(canvas(page)).toHaveAttribute('data-shows', 'change:nose');
  await expect.poll(async () => (await marks(page)).tags.map((one) => one.label)).toEqual(['Before', 'After']);
  await tab(page, 'Results').click();
  await expect(results(page).getByRole('columnheader')).toHaveText(['Before', 'After']);
  await expect(cells(page, 'Size').nth(1)).toHaveText(/× 55\.00 mm$/);
  await expect(cells(page, 'Overhangs')).toHaveText(['Pass', 'Pass']);
  await expect(results(page).getByRole('row').filter({ hasText: 'Mass' })).toHaveAttribute('data-differs', 'true');
  await expect(results(page).getByRole('row').filter({ hasText: 'Material' })).toHaveAttribute('data-differs', 'false');
  await picture(page, info, 'before and after');

  // Two parts can be compared meanwhile, and the other tools speak of the model without the change.
  await results(page).getByRole('button', { name: 'Two parts' }).click();
  await expect(canvas(page)).not.toHaveAttribute('data-shows', 'change:nose');
  await tool(page, 'Mass').click();
  await expect(results(page)).toContainText('These values are those of the model without it. Compare shows both.');
  await tool(page, 'Compare').click();
  await expect(canvas(page)).toHaveAttribute('data-shows', 'change:nose');

  await tab(page, 'Assistant · waiting').click();
  await decide.getByRole('button', { name: 'Accept' }).click();
  await expect(tool(page, 'Compare')).toHaveAttribute('aria-pressed', 'true');
  await expect(canvas(page)).not.toHaveAttribute('data-shows', 'change:nose');
  expect(errors).toEqual([]);
});

test('Strength is greyed out and says why, and the palette has every tool', async ({ page }) => {
  await openProject(page);
  await expect(tool(page, 'Strength')).toBeDisabled();
  await expectReason(tool(page, 'Strength'), 'The app cannot work out yet how much load a part holds.');
  await mode(page, 'Design').click();
  await expect(bar(page)).toHaveCount(0);
  await page.keyboard.press('Control+k');
  await page.getByRole('dialog').getByRole('combobox').fill('overhang map');
  await page.keyboard.press('Enter');
  await expect(mode(page, 'Analyze')).toHaveAttribute('aria-pressed', 'true');
  await expect(tool(page, 'Overhang map')).toHaveAttribute('aria-pressed', 'true');
  // Its row opens the check that judges the overhang.
  await row(page, 'wheel').getByRole('button').click();
  await results(page).getByRole('button', { name: 'Show in Checks' }).click();
  await expect(page.getByRole('region', { name: 'Checks and history' }).getByRole('region', { name: 'Wheel', exact: true }).locator('li[data-check="overhang"]')).toBeFocused();
});

test('the mode speaks German', async ({ page }, info) => {
  await openProject(page);
  await page.keyboard.press('Control+k');
  await page.getByRole('dialog').getByRole('combobox').fill('Deutsch');
  await page.keyboard.press('Enter');
  const tools = page.getByRole('toolbar', { name: 'Werkzeuge der Analyse' });
  await expect(tools.getByRole('button')).toHaveText(['Masse', 'Schwerpunkt', 'Balance', 'Festigkeit', 'Überhangkarte', 'Vergleichen']);
  await tools.getByRole('button', { name: 'Überhangkarte' }).click();
  await expect(page.getByRole('region', { name: 'Was die Farben bedeuten' })).toContainText('braucht Stützen');
  // The bar does not run under the view menu or out of the view.
  const box = (await tools.boundingBox())!;
  const view = (await canvas(page).boundingBox())!;
  expect(box.x).toBeGreaterThanOrEqual(view.x);
  expect(box.x + box.width).toBeLessThanOrEqual(view.x + view.width - 100);
  await picture(page, info, 'in German');
});
