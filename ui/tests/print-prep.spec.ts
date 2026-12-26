import { expect, test, type Page } from '@playwright/test';
import { open } from './app';

// Print prep (spec section 7, "Modes"; F-506, F-801, F-802, F-903 to F-906):
// the list of parts by what they need, one part on the plate it prints on,
// the fit report beside the assistant and the print records below the
// model. The core says what each part needs, which edit made a print
// outdated and how a part lies; the window only shows it.

const left = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const right = (page: Page) => page.getByRole('complementary', { name: 'Assistant', exact: true });
const bottom = (page: Page) => page.getByRole('region', { name: 'Checks and history' });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const bar = (page: Page) => page.getByRole('toolbar', { name: 'Print prep tools' });
const tool = (page: Page, name: string) => bar(page).getByRole('button', { name, exact: true });
const group = (page: Page, name: string) => left(page).getByRole('region', { name, exact: true });
const line = (page: Page, part: string) => left(page).locator(`[data-prep-part="${part}"]`);
const pick = (page: Page, part: string) => line(page, part).getByRole('button').first().click();
const card = (page: Page) => left(page).getByRole('region', { name: 'Printer', exact: true });
const tab = (page: Page, name: string) => page.getByRole('tab', { name, exact: true });
const records = (page: Page) => bottom(page).getByRole('table', { name: 'Print records' }).locator('tbody tr');
const mode = (page: Page, name: string) => page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name });
const undo = (page: Page) => page.getByRole('banner').getByRole('button', { name: 'Undo' });
const message = (page: Page) => right(page).getByRole('textbox', { name: 'Message to the assistant' });
const offPlate = (page: Page) => page.getByRole('status', { name: 'View status' }).locator('[data-off-plate]');

async function openProject(page: Page, name: string) {
  const opened = await open(page);
  await page.evaluate((n) => window.__acwMockCore?.pickFolder(`/projects/${n}`), name);
  await left(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(page.getByRole('banner')).toContainText(name);
  return opened;
}

async function openPrep(page: Page, name: string) {
  const opened = await openProject(page, name);
  await mode(page, 'Print prep').click();
  await expect(bar(page)).toBeVisible();
  return opened;
}

const sent = (page: Page) =>
  page.evaluate(() =>
    (window.__acwMockCore?.calls ?? [])
      .filter((c) => c.command === 'edit_call' || c.command === 'export_call')
      .map((c) => (c.args as { tool: string }).tool),
  );

const setParameter = (page: Page, name: string, value: string, label: string) =>
  page.evaluate(
    async ([n, v, l]) => {
      const core = window.__acwMockCore!;
      const { slices } = await core.invoke('project_snapshot');
      await core.invoke('edit_call', { tool: 'set_parameter', input: { name: n, value: v }, label: l, based_on: slices.project!.revision });
    },
    [name, value, label] as const,
  );

/** Clicks the view where the point `at` of the plate shows, in mm from its front-left corner. */
async function clickOnPlate(page: Page, at: [number, number, number]) {
  await expect(canvas(page)).toHaveAttribute('data-plate');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
  const [x, y] = await page.evaluate((p) => window.__acwScene?.screenPoint(p) ?? [0, 0], at);
  await canvas(page).click({ position: { x: x!, y: y! } });
}

/** What the view shows, to tell two parts apart. */
const picture = (page: Page) => canvas(page).screenshot();

for (const colorScheme of ['light', 'dark'] as const) {
  test.describe(`in the ${colorScheme} theme`, () => {
    test.use({ colorScheme });

    test('takes a checked part to "Fit confirmed" without another mode', async ({ page }, info) => {
      const { errors, outside } = await openPrep(page, 'enclosure');
      await expect(group(page, 'Ready to export')).toContainText('Lid');
      await pick(page, 'lid');
      // The part alone on its plate, with the plate's size and its one zone.
      await expect(canvas(page)).toHaveAttribute('data-plate', '256x256');
      await expect(canvas(page)).toHaveAttribute('data-zones', '1');
      await expect(canvas(page)).toHaveAttribute('data-bodies', '1');

      // Orient: the ways to lie, side by side.
      await tool(page, 'Orient').click();
      const ways = bottom(page).getByRole('table', { name: 'Ways to lay lid on the plate' });
      await expect(ways).toBeVisible();
      await ways.locator('tr[data-way="plate.end"]').getByRole('button', { name: 'Use' }).click();
      await expect(ways.locator('tr[data-way="plate.end"]')).toContainText('In use');
      await expect(canvas(page)).toHaveAttribute('data-bodies', '1');

      // To the slicer. The file's name shows below the part.
      await tool(page, 'Open in Bambu Studio').click();
      await expect(group(page, 'To print')).toContainText('Lid');
      await expect(line(page, 'lid')).toContainText(/Opened exports\/Lid-[0-9a-f]{8}-print\.3mf in Bambu Studio/);

      // Printed.
      await tool(page, 'Mark as printed…').click();
      await expect(tab(page, 'Fit report')).toHaveAttribute('aria-selected', 'true');
      await right(page).getByRole('button', { name: 'Record' }).click();
      await expect(group(page, 'Report the fit')).toContainText('Lid');
      await expect(page.getByText(/^Printed version [0-9a-f]{8}\. Click a hole, seat or joint to report it\.$/)).toBeVisible();
      await page.screenshot({ path: info.outputPath(`print-prep-${colorScheme}.png`) });

      // It fits.
      await tab(page, 'Assistant').click();
      await tool(page, 'Report fit').click();
      await right(page).getByRole('button', { name: 'Everything else fits' }).click();
      await expect(group(page, 'Fit confirmed')).toContainText('Lid');
      await expect(bottom(page)).toContainText('Next step:');
      await tab(page, 'Print records').click();
      await expect(records(page).first()).toContainText('Fit confirmed');

      await expect(mode(page, 'Print prep')).toHaveAttribute('aria-pressed', 'true');
      expect(await sent(page)).toEqual(['set_orientation', 'open_in_slicer', 'record_print', 'report_fit']);
      expect(errors).toEqual([]);
      expect(outside).toEqual([]);
    });
  });
}

test('an edit puts a printed part under Reprint with its name, and undo takes it off (F-905)', async ({ page }) => {
  const { errors } = await openPrep(page, 'workshop');
  await pick(page, 'motor_mount');
  await tool(page, 'Mark as printed…').click();
  await right(page).getByRole('button', { name: 'Record' }).click();
  await expect(group(page, 'Report the fit')).toContainText('Motor mount');

  await setParameter(page, 'base_t', '5 mm', 'Thicker <b>base</b>');
  await setParameter(page, 'base_t', '6 mm', 'Thicker still');
  await expect(group(page, 'Reprint')).toContainText('Motor mount');
  // Each part shows once, and the edit's name is text (F-810).
  await expect(line(page, 'motor_mount')).toHaveCount(1);
  await expect(line(page, 'motor_mount')).toContainText('Changed since the print: Thicker <b>base</b>');
  await tab(page, 'Print records').click();
  const record = records(page).filter({ hasText: 'Motor mount' });
  await expect(record).toHaveAttribute('data-standing', 'outdated');
  await expect(record).toContainText('Outdated · Thicker <b>base</b>');
  await expect(right(page)).toContainText('Thicker <b>base</b>');

  await undo(page).click();
  await expect(group(page, 'Reprint')).toContainText('Motor mount');
  await undo(page).click();
  await expect(group(page, 'Reprint')).toHaveCount(0);
  await expect(group(page, 'Report the fit')).toContainText('Motor mount');
  await expect(record).toHaveAttribute('data-standing', 'pending');
  expect(errors).toEqual([]);
});

test('the plate shows one part, also a hidden one, as it lies there, and the other modes show all', async ({ page }) => {
  const { errors } = await openProject(page, 'car');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '3');
  await expect(canvas(page)).not.toHaveAttribute('data-plate');
  await left(page).getByRole('button', { name: 'Hide Side pod' }).click();
  await mode(page, 'Print prep').click();
  // Without a pick it is the first of the list, and nothing is selected for the user.
  await expect(line(page, 'nose_cone').getByRole('button').first()).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByRole('region', { name: 'Selection' })).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
  const nose = await picture(page);
  await pick(page, 'side_pod');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');
  expect((await picture(page)).equals(nose)).toBe(false);
  await expect(page.getByText('Hidden parts')).toHaveCount(0);
  // In the middle of the plate: a click there names the part's top.
  await clickOnPlate(page, [128, 128, 40]);
  await expect(page.getByRole('region', { name: 'Selection' })).toContainText('Side pod: body.end');

  await page.keyboard.press('Control+1');
  await expect(canvas(page)).not.toHaveAttribute('data-plate');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  await expect(page.getByRole('status', { name: 'View status' })).toContainText('Hidden parts: 1');
  expect(errors).toEqual([]);
});

test('the plate and the printer card follow the part’s target (F-800, F-801)', async ({ page }) => {
  const { errors } = await openPrep(page, 'hinges');
  await expect(card(page)).toContainText('Bambu Lab P1S');
  await expect(card(page)).toContainText('0.4 mm nozzle · PLA · Bambu Textured PEI Plate');
  await expect(card(page)).toContainText('Fit table: default, not calibrated');

  await card(page).getByRole('button', { name: 'Change…' }).click();
  const picker = page.getByRole('dialog', { name: 'What mount is made for' });
  await expect(picker).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(card(page).getByRole('button', { name: 'Change…' })).toBeFocused();
  await page.keyboard.press('Enter');
  await picker.getByLabel('Material').selectOption('PETG');
  await picker.getByRole('button', { name: 'Change', exact: true }).click();
  await expect(card(page)).toContainText('0.4 mm nozzle · PETG');
  // The other part keeps its own.
  await pick(page, 'lid');
  await expect(card(page)).toContainText('0.4 mm nozzle · PLA');

  await card(page).getByRole('button', { name: 'Print fit coupon' }).click();
  await expect(page.getByRole('dialog', { name: 'Settings' })).toContainText('Bambu Lab P1S');
  expect(errors).toEqual([]);
});

test('a hole clicked on the plate is found in the fit report (F-904)', async ({ page }) => {
  const { errors } = await openPrep(page, 'hinges');
  await tool(page, 'Report fit').click();
  const seat = right(page).locator('li[data-feature="seat"]');
  await expect(seat).toHaveAttribute('aria-current', 'false');
  // The report brings the part near, or its small holes could not be clicked.
  const width = () =>
    page.evaluate(() => {
      const [a, b] = [window.__acwScene?.screenPoint([98, 128, 8]), window.__acwScene?.screenPoint([158, 128, 8])];
      return a && b ? Math.hypot(a[0] - b[0], a[1] - b[1]) : 0;
    });
  await expect.poll(width).toBeGreaterThan(300);
  const hint = page.getByText(/^Printed version [0-9a-f]{8}\. Click a hole, seat or joint to report it\.$/);
  await expect(hint).toBeVisible();
  await clickOnPlate(page, [128, 128, 8]);
  await expect(page.getByRole('region', { name: 'Selection' })).toContainText('Mount: seat[c]');
  await expect(hint).toHaveCount(0);
  await expect(seat).toHaveAttribute('aria-current', 'true');
  // The camera stays while the user reports.
  const near = await width();
  await seat.locator('.answers label', { hasText: 'Fits' }).click();
  await expect(seat.getByRole('radio', { name: 'Fits' })).toBeChecked();
  expect(await width()).toBeCloseTo(near);
  // A standard view shows the whole plate again.
  await page.keyboard.press('0');
  await expect.poll(width).toBeLessThan(200);
  expect(errors).toEqual([]);
});

test('what cannot run is grey and says why, and an empty plate says so', async ({ page }) => {
  const { errors } = await openPrep(page, 'turned');
  await expect(tool(page, 'Split')).toBeDisabled();
  await expect(tool(page, 'Split')).toHaveAttribute('title', 'Parts cannot be split for the printer yet.');
  await expect(tool(page, 'Plate')).toBeDisabled();
  await expect(tool(page, 'Plate')).toHaveAttribute('title', 'A plate holds one part for now. Arrange several in the slicer.');
  await expect(tool(page, 'Report fit')).toBeDisabled();
  await expect(tool(page, 'Report fit')).toHaveAttribute('title', 'Print the part and mark it as printed first.');

  // The face it lay on is gone (F-106): the plate is empty until it lies another way.
  await pick(page, 'motor_mount');
  await expect(offPlate(page)).toHaveAttribute('data-off-plate', 'lost');
  await expect(canvas(page)).toHaveAttribute('data-plate', '256x256');
  await expect(canvas(page)).toHaveAttribute('data-bodies', '0');
  await offPlate(page).getByRole('button', { name: 'Orient' }).click();
  await bottom(page).getByRole('button', { name: 'Lay it as modeled' }).click();
  await expect(offPlate(page)).toHaveCount(0);
  await expect(canvas(page)).toHaveAttribute('data-bodies', '1');

  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/no-target'));
  await page.keyboard.press('Control+O');
  await expect(page.getByRole('banner')).toContainText('no-target');
  await expect(offPlate(page)).toHaveText(/^Motor mount is made for no printer yet, so it has no plate\./);
  await expect(canvas(page)).not.toHaveAttribute('data-plate');
  await expect(card(page)).toContainText('No target yet');
  await offPlate(page).getByRole('button', { name: 'Change…' }).click();
  await expect(page.getByRole('dialog', { name: 'What Motor mount is made for' })).toBeVisible();
  expect(errors).toEqual([]);
});

test('a half-written message and a half-written note outlast the tabs and the modes', async ({ page }) => {
  const { errors } = await openPrep(page, 'hinges');
  await message(page).fill('Make the seat deeper');
  await tool(page, 'Mark as printed…').click();
  await expect(message(page)).toBeHidden();
  const note = right(page).getByRole('textbox', { name: /Note/ });
  await note.fill('A little stringing');
  await tab(page, 'Assistant').click();
  await expect(message(page)).toHaveValue('Make the seat deeper');
  await mode(page, 'Design').click();
  // The other modes show the prints in the project panel, and the assistant alone on the right.
  await expect(left(page).getByRole('textbox', { name: /Note/ })).toHaveValue('A little stringing');
  await expect(message(page)).toHaveValue('Make the seat deeper');
  await expect(tab(page, 'Fit report')).toHaveCount(0);
  await mode(page, 'Print prep').click();
  await tab(page, 'Fit report').click();
  await expect(note).toHaveValue('A little stringing');
  await right(page).getByRole('button', { name: 'Cancel' }).click();
  await expect(note).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('the print records list every print, and a click shows one on its plate (F-903)', async ({ page }) => {
  const { errors } = await openPrep(page, 'hinges');
  await tab(page, 'Print records').click();
  await expect(records(page)).toHaveCount(2);
  await expect(records(page).first()).toContainText(/Lid\s*[0-9a-f]{8}\s*Dec 22, 2026\s*PLA\s*Report pending/);
  await records(page).first().getByRole('button', { name: 'Lid' }).click();
  await expect(line(page, 'lid').getByRole('button').first()).toHaveAttribute('aria-pressed', 'true');
  await expect(right(page).getByRole('group', { name: 'How the print of lid fits' })).toBeVisible();

  // The tab is Print prep's: another mode shows the checks, and coming back the records.
  await mode(page, 'Design').click();
  await expect(tab(page, 'Print records')).toHaveCount(0);
  await expect(tab(page, 'Checks')).toHaveAttribute('aria-selected', 'true');
  await page.keyboard.press('Control+K');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('Show print records');
  await page.keyboard.press('Enter');
  await expect(mode(page, 'Print prep')).toHaveAttribute('aria-pressed', 'true');
  await expect(records(page)).toHaveCount(2);
  expect(errors).toEqual([]);
});

/** Asks the mocked model for a deeper `part`, and approves its plan, so the change waits. */
async function propose(page: Page, part: string) {
  await page.evaluate((id) => {
    const core = window.__acwMockCore;
    const call = { state: 'ok' as const, code: null, detail: null };
    const plan = { steps: ['Make it deeper'], assertions: [{ id: 'deep', kind: 'size', part: id, axis: 'Z', min_mm: 29, max_mm: 31 }] };
    core?.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input: plan, ...call }] });
    core?.scriptReply({ pieces: ['Building.'], calls: [{ id: 'b', tool: 'set_feature', input: { part: id, id: 'body', set: { distance_mm: 30 } }, ...call }] });
    core?.scriptReply({ pieces: ['Built.'] });
  }, part);
  await message(page).fill('Deeper');
  await page.keyboard.press('Enter');
  await right(page).getByRole('region', { name: 'Plan from the assistant' }).getByRole('button', { name: 'Approve' }).click();
  await expect(right(page).getByRole('group', { name: "The assistant's change" })).toBeVisible();
}

test('a change of the part on the plate shows there as a ghost, with the assistant beside it (F-205)', async ({ page }) => {
  const { errors } = await openPrep(page, 'car');
  await pick(page, 'wheel_rear');
  await propose(page, 'wheel_rear');
  await expect(mode(page, 'Print prep')).toHaveAttribute('aria-pressed', 'true');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await right(page).getByRole('group', { name: "The assistant's change" }).getByRole('button', { name: 'Accept' }).click();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  expect(errors).toEqual([]);
});

test('a change of another part shows in Design, where all of it shows (F-205)', async ({ page }) => {
  const { errors } = await openPrep(page, 'car');
  await pick(page, 'nose_cone');
  await propose(page, 'wheel_rear');
  await expect(mode(page, 'Design')).toHaveAttribute('aria-pressed', 'true');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  expect(errors).toEqual([]);
});

test('another part can go on the plate while a change waits', async ({ page }) => {
  const { errors } = await openPrep(page, 'car');
  await pick(page, 'wheel_rear');
  await propose(page, 'wheel_rear');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  await pick(page, 'nose_cone');
  await expect(line(page, 'nose_cone').getByRole('button').first()).toHaveAttribute('aria-pressed', 'true');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '0');
  await expect(mode(page, 'Print prep')).toHaveAttribute('aria-pressed', 'true');
  await pick(page, 'wheel_rear');
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  expect(errors).toEqual([]);
});

/** Has the mocked model ask for approval of a plan, the next time it is asked. */
const scriptPlan = (page: Page) =>
  page.evaluate(() => {
    const plan = { steps: ['Make it deeper'], assertions: [{ id: 'deep', kind: 'size', part: 'mount', axis: 'Z', min_mm: 29, max_mm: 31 }] };
    window.__acwMockCore?.scriptReply({ pieces: ['A plan.'], calls: [{ id: 'p', tool: 'submit_plan', input: plan, state: 'ok', code: null, detail: null }] });
  });

test('what the assistant waits for takes the place of the fit report', async ({ page }) => {
  const { errors } = await openPrep(page, 'hinges');
  await scriptPlan(page);
  await message(page).fill('Deeper');
  // Sent and turned away from at once: the answer comes while the report shows.
  await page.evaluate(() => {
    const press = (id: string) => document.querySelector<HTMLElement>(`[data-action="${id}"]`)?.click();
    press('chat.send');
    press('prep.showFit');
  });
  const plan = right(page).getByRole('region', { name: 'Plan from the assistant' });
  await expect(plan).toBeVisible();
  await expect(tab(page, 'Assistant')).toHaveAttribute('aria-selected', 'true');
  // The user may go back to the report: the tab says who waits.
  await tab(page, 'Fit report').click();
  await expect(tab(page, 'Assistant · waiting')).toBeVisible();
  await expect(plan).toBeHidden();
  await tab(page, 'Assistant · waiting').click();
  await expect(plan).toBeVisible();
  expect(errors).toEqual([]);
});

test('a note half written stays in front when the assistant waits', async ({ page }) => {
  const { errors } = await openPrep(page, 'hinges');
  await scriptPlan(page);
  await message(page).fill('Deeper');
  await tool(page, 'Mark as printed…').click();
  const note = right(page).getByRole('textbox', { name: /Note/ });
  await note.fill('A little');
  await page.evaluate(() => document.querySelector<HTMLElement>('[data-action="chat.send"]')?.click());
  await expect(tab(page, 'Assistant · waiting')).toBeVisible();
  await expect(note).toBeFocused();
  await page.keyboard.type(' stringing');
  await expect(note).toHaveValue('A little stringing');
  expect(errors).toEqual([]);
});

test('a form of the folded project tree opens the tree', async ({ page }) => {
  const { errors } = await openPrep(page, 'workshop');
  const run = async (words: string) => {
    await page.keyboard.press('Control+K');
    await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill(words);
    await page.keyboard.press('Enter');
  };
  const tree = left(page).getByRole('button', { name: /^Project tree/ });
  await run('Add a parameter');
  await expect(tree).toHaveAttribute('aria-expanded', 'true');
  await expect(left(page).getByRole('textbox', { name: 'Name' })).toBeFocused();
  await page.keyboard.press('Escape');
  await tree.click();
  await expect(tree).toHaveAttribute('aria-expanded', 'false');
  await run('Rename base_t');
  await expect(tree).toHaveAttribute('aria-expanded', 'true');
  await expect(left(page).locator('input:focus')).toHaveValue('base_t');
  expect(errors).toEqual([]);
});

test('a section keeps its share of the part on the way to the plate, from part to part and back', async ({ page }) => {
  const { errors } = await openProject(page, 'car');
  await page.keyboard.press('s');
  await page.getByRole('radio', { name: 'X' }).check();
  const slider = page.getByRole('slider', { name: 'Cut at' });
  const share = () =>
    slider.evaluate((node) => {
      const { value, min, max } = node as HTMLInputElement;
      return (Number(value) - Number(min)) / (Number(max) - Number(min));
    });
  await expect.poll(share).toBeCloseTo(0.5, 1);
  await mode(page, 'Print prep').click();
  await expect(canvas(page)).toHaveAttribute('data-plate');
  await expect.poll(share).toBeCloseTo(0.5, 1);
  await pick(page, 'side_pod');
  await expect(line(page, 'side_pod').getByRole('button').first()).toHaveAttribute('aria-pressed', 'true');
  await expect.poll(share).toBeCloseTo(0.5, 1);
  await mode(page, 'Design').click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '3');
  await expect.poll(share).toBeCloseTo(0.5, 1);
  expect(errors).toEqual([]);
});

test('the project tree is folded below the list, and every button is in the palette (NF-20)', async ({ page }) => {
  const { errors } = await openPrep(page, 'hinges');
  const tree = left(page).getByRole('button', { name: /^Project tree/ });
  await expect(tree).toHaveAttribute('aria-expanded', 'false');
  await expect(tree).toContainText('2 parts');
  await expect(left(page).getByRole('button', { name: 'Hide mount' })).toBeHidden();
  await tree.click();
  // One part shows here, so there is none to hide.
  await expect(left(page).getByRole('button', { name: 'Hide mount' })).toBeDisabled();
  await tree.click();

  const shown = await page
    .locator('button[data-action]:visible')
    .evaluateAll((nodes) => nodes.filter((n) => !(n as HTMLButtonElement).disabled).map((n) => (n as HTMLElement).dataset.action!));
  for (const id of ['prep.orient', 'prep.report', 'print.record.mount', 'export.slicer.mount', 'prep.part.lid', 'prep.showFit']) {
    expect(shown).toContain(id);
  }
  await page.keyboard.press('Control+K');
  const listed = await page
    .getByRole('dialog', { name: 'Command palette' })
    .getByRole('option')
    .evaluateAll((nodes) => nodes.map((n) => n.getAttribute('data-action-id') ?? ''));
  // The search field opens the palette itself; the others have another entry in it that does the same.
  const twins = new Set(['palette.toggle', 'language.toggle', 'prep.target', 'prep.coupon', 'prep.showAssistant']);
  // "Why?" of a check that passes is left out too (F-208): a car of thirty parts has hundreds.
  const passes = (id: string) => id.startsWith('checks.why.');
  expect(shown.filter((id) => !listed.includes(id) && !twins.has(id) && !passes(id))).toEqual([]);
  expect(errors).toEqual([]);
});

test('a long conversation never lets a jump scroll the whole window', async ({ page }) => {
  const { errors } = await openPrep(page, 'hinges');
  for (let i = 0; i < 6; i += 1) {
    await page.evaluate((n) => window.__acwMockCore?.scriptReply({ pieces: [`Answer ${n}.\n${'One more line.\n'.repeat(12)}`] }), i);
    await message(page).fill(`Question ${i}`);
    await page.keyboard.press('Enter');
    await expect(right(page)).toContainText(`Answer ${i}.`);
    await expect(right(page).getByRole('button', { name: 'Send' })).toBeVisible();
  }
  // The conversation scrolls in its own list: nothing in it makes the page longer.
  expect(await page.evaluate(() => document.body.scrollHeight - document.body.clientHeight)).toBe(0);
  await tool(page, 'Orient').click();
  await expect(bottom(page).getByRole('table', { name: 'Ways to lay mount on the plate' })).toBeVisible();
  expect(await page.evaluate(() => document.body.scrollTop + window.scrollY)).toBe(0);
  await expect(mode(page, 'Print prep')).toBeInViewport();
  expect(errors).toEqual([]);
});

test('fits a small window, and speaks German (NF-19)', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 700 });
  const { errors } = await openPrep(page, 'hinges');
  await tool(page, 'Report fit').click();
  // Every button of the tool bar stays in the view, clear of the view menu.
  const view = (await canvas(page).boundingBox())!;
  const menu = (await page.getByRole('button', { name: /^View: / }).boundingBox())!;
  for (const button of await bar(page).getByRole('button').all()) {
    const box = (await button.boundingBox())!;
    expect(box.x).toBeGreaterThanOrEqual(view.x);
    expect(box.x + box.width <= menu.x || box.y >= menu.y + menu.height).toBe(true);
  }
  await page.getByRole('contentinfo', { name: 'Status' }).getByRole('button', { name: 'EN', exact: true }).click();
  const panel = page.getByRole('complementary', { name: 'Projekt', exact: true });
  await expect(panel.getByRole('region', { name: 'Passung melden' })).toContainText('Mount');
  await expect(page.getByRole('toolbar', { name: 'Werkzeuge der Druckvorbereitung' })).toContainText('Ausrichten');
  await expect(page.getByRole('tab', { name: 'Passung', exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});
