import { expect, test, type Page } from '@playwright/test';
import type { CommandName } from '../src/lib/core/types';
import { expectReason, heldReply, open, steps } from './app';

// The Design tool bar (F-101, F-902, AC-23; docs/architecture.md, "Design
// tool bar"): each button's form with and without a selection, in both
// themes, the call it sends, and when the bar is locked. Sketch has a form
// of its own, in by-hand.spec.ts. The mocked core
// lists the tools the core itself lists; crates/acw-app/tests/rebuild.rs
// sends the same calls to the real kernel.

const panel = (page: Page) => page.getByRole('complementary', { name: 'Project', exact: true });
const canvas = (page: Page) => page.getByRole('main').locator('canvas');
const bar = (page: Page) => page.getByRole('toolbar', { name: 'Design tools' });
const button = (page: Page, name: string) => bar(page).getByRole('button', { name, exact: true });
const form = (page: Page, name: string) => page.getByRole('dialog', { name, exact: true });
const feature = (page: Page, id: string) => page.locator(`[data-feature="${id}"]`);
const add = (page: Page, name: string) => form(page, name).getByRole('button', { name: 'Add' });

async function openGearbox(page: Page) {
  const opened = await open(page);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  return opened;
}

/** Clicks the canvas where the model's point `at` shows. */
async function clickAt(page: Page, at: [number, number, number], options: Parameters<ReturnType<typeof canvas>['click']>[0] = {}) {
  const point = await page.evaluate((p) => window.__acwScene?.screenPoint(p), at);
  if (!point) throw new Error('no scene');
  await canvas(page).click({ position: { x: point[0], y: point[1] }, ...options });
}

const sent = (page: Page, command: CommandName) =>
  page.evaluate((c) => window.__acwMockCore?.calls.filter((call) => call.command === c).map((call) => call.args) ?? [], command);
/** The tool and the input of each hand edit so far. */
const edits = async (page: Page) =>
  ((await sent(page, 'edit_call')) as { tool: string; input: Record<string, unknown> }[]).map(({ tool, input }) => ({ tool, input }));

// The motor mount is 60 × 40 × 4 mm, at x 0 to 60 and y -20 to 20. These
// points stay clear of an open form.
const TOP: [number, number, number] = [55, 0, 4];
const FRONT_EDGE: [number, number, number] = [58, -20, 4];
const RIGHT_EDGE: [number, number, number] = [60, 0, 4];
const TOP_FACE = { face: 'base.end' };
const FRONT = ['base.end', 'base.side[front]'];
const RIGHT = ['base.end', 'base.side[right]'];

const BUTTONS = ['Sketch', 'Extrude', 'Revolve', 'Loft', 'Fillet', 'Hole', 'Pattern', 'Mirror', 'Gear', 'Component', 'Import'];

for (const colorScheme of ['light', 'dark'] as const) {
  test.describe(`in the ${colorScheme} theme`, () => {
    test.use({ colorScheme });

    test('every button opens its form, which asks for what is not picked (F-902)', async ({ page }, info) => {
      const { errors, outside } = await openGearbox(page);
      await expect(bar(page).getByRole('button')).toHaveText(BUTTONS);

      // With two parts and nothing picked, a form asks for the part first,
      // or for the edge or face that says which part it is.
      const asks: [string, string][] = [
        ['Extrude', 'Pick a part: here, in the project tree or in the view.'],
        ['Revolve', 'Pick a part: here, in the project tree or in the view.'],
        ['Loft', 'Pick a part: here, in the project tree or in the view.'],
        ['Fillet', 'Pick an edge in the view. Shift adds more.'],
        ['Hole', 'Pick a flat face in the view.'],
        ['Pattern', 'Pick a part: here, in the project tree or in the view.'],
        ['Mirror', 'Pick a part: here, in the project tree or in the view.'],
        ['Gear', 'Pick a part: here, in the project tree or in the view.'],
        ['Component', 'Pick a part: here, in the project tree or in the view.'],
      ];
      for (const [name, ask] of asks) {
        await button(page, name).click();
        await expect(button(page, name)).toHaveAttribute('aria-pressed', 'true');
        await expect(form(page, name).getByRole('status')).toHaveText(ask);
        await expect(add(page, name)).toHaveCount(0);
      }

      // With the part known, each asks for its own fields, and sends nothing before they are filled.
      await form(page, 'Component').getByLabel('Part').selectOption('motor_mount');
      const fields: [string, string[]][] = [
        ['Extrude', ['Part', 'Sketch', 'Distance', 'Operation', 'Direction optional', 'Name', 'Why']],
        ['Revolve', ['Part', 'Sketch', 'Axis', 'Operation', 'Angle optional', 'Name', 'Why']],
        ['Loft', ['Part', 'Outline', 'Operation', 'Straight sides optional', 'Name', 'Why']],
        ['Pattern', ['In a line', 'Around an axis', 'Part', 'Base', 'Bolt holes', 'Direction', 'Count, with the original', 'Spacing', 'Name', 'Why']],
        ['Mirror', ['Part', 'Base', 'Bolt holes', 'Mirror plane', 'Name', 'Why']],
        [
          'Gear',
          [
            ...['Pitch', 'Module', 'Pair', 'Part', 'Stands on', 'Pitch', 'Teeth', 'Width', 'Bought, not printed optional', 'Shaft diameter optional', 'Across the flat optional', 'Fit optional'],
            ...['Offset from the face optional', 'Turned by optional', 'Turn round optional', 'Pressure angle optional', 'Name', 'Why'],
          ],
        ],
        ['Component', ['Part', 'Component', 'Stands on', 'Offset from the face optional', 'Turn round optional', 'Turned by optional', 'Name', 'Why']],
      ];
      await panel(page).locator('[data-action="selection.part.motor_mount"]').click();
      const hints: Record<string, string> = {
        Loft: 'A loft needs two sketches or more.',
        Pattern: 'Pick the features to copy, here or in the project tree.',
        Mirror: 'Pick the features to copy, here or in the project tree.',
      };
      for (const [name, labels] of fields) {
        await button(page, name).click();
        await expect(form(page, name)).toContainText(hints[name] ?? '');
        await expect(form(page, name).locator('label')).toHaveText(labels, { useInnerText: true });
        await expect(add(page, name)).toBeDisabled();
        await info.attach(`${name}, ${colorScheme}`, { body: await page.screenshot(), contentType: 'image/png' });
      }
      expect(await edits(page)).toEqual([]);
      expect(errors).toEqual([]);
      expect(outside).toEqual([]);
    });

    test('a fillet, a chamfer and a hole take their pick before or after the form opens (F-101, AC-23)', async ({ page }) => {
      const { errors } = await openGearbox(page);
      // The form is there first: a pick names the part and fills the field.
      await button(page, 'Fillet').click();
      await clickAt(page, FRONT_EDGE);
      const fillet = form(page, 'Fillet');
      await expect(fillet.getByLabel('Part')).toHaveValue('motor_mount');
      const edges = fillet.getByRole('list', { name: 'Edges' }).getByRole('listitem');
      await expect(edges).toHaveText(['Motor mount: the edge between base.end and base.side[front]']);
      // The next thing to do is the size.
      await expect(fillet.getByLabel('Radius')).toBeFocused();
      await page.keyboard.type('1,5');
      // A face is no edge. The radius stays while the right thing is picked.
      await clickAt(page, TOP);
      await expect(fillet.getByLabel('Radius')).toBeFocused();
      await expect(fillet.getByRole('status')).toHaveText(['Only edges of one body go in here. Pick an edge in the view. Shift adds more.']);
      await expect(add(page, 'Fillet')).toBeDisabled();
      await clickAt(page, FRONT_EDGE);
      await clickAt(page, RIGHT_EDGE, { modifiers: ['Shift'] });
      await expect(edges).toHaveCount(2);
      await expect(fillet.getByLabel('Radius')).toHaveValue('1,5');
      await add(page, 'Fillet').click();
      await expect(fillet).toHaveCount(0);
      await expect(button(page, 'Fillet')).toHaveAttribute('aria-pressed', 'false');
      await expect(feature(page, 'motor_mount.fillet_1')).toHaveAttribute('aria-selected', 'true');

      // What is picked already is in the form, and a chamfer is one click away.
      await clickAt(page, RIGHT_EDGE);
      await button(page, 'Fillet').click();
      await expect(edges).toHaveCount(1);
      await fillet.getByRole('radio', { name: 'Chamfer' }).check();
      const chamfer = form(page, 'Chamfer');
      await expect(chamfer.getByLabel('Name')).toHaveValue('chamfer_1');
      await chamfer.getByLabel('Distance', { exact: true }).fill('base_t / 4');
      await page.keyboard.press('Enter');
      await expect(chamfer).toHaveCount(0);

      await clickAt(page, TOP);
      await button(page, 'Hole').click();
      const hole = form(page, 'Hole');
      await expect(hole.getByRole('list', { name: 'Face' }).getByRole('listitem')).toHaveText(['Motor mount: base.end']);
      await hole.getByLabel('Kind').selectOption({ label: 'Heat-set insert' });
      await hole.getByLabel('Size, such as M3').fill('M3');
      await hole.getByLabel('Position X').fill('10');
      await hole.getByLabel('Position Y').fill('-5');
      await add(page, 'Hole').click();
      await expect(hole).toHaveCount(0);

      expect(await edits(page)).toEqual([
        {
          tool: 'add_fillet',
          input: {
            part: 'motor_mount',
            id: 'fillet_1',
            intent: 'Fillet',
            edges: [
              { id: 'e1', edge: FRONT },
              { id: 'e2', edge: RIGHT },
            ],
            radius_mm: 1.5,
          },
        },
        {
          tool: 'add_chamfer',
          input: {
            part: 'motor_mount',
            id: 'chamfer_1',
            intent: 'Chamfer',
            edges: [{ id: 'e1', edge: RIGHT }],
            distance_mm: { expr: 'base_t / 4' },
          },
        },
        {
          tool: 'add_hole',
          input: {
            part: 'motor_mount',
            id: 'hole_1',
            intent: 'Hole',
            on: TOP_FACE,
            kind: 'heat_insert',
            size: 'M3',
            at: [{ id: 'p1', at_mm: [10, -5] }],
          },
        },
      ]);
      // Each is one step, and one undo takes one back.
      await page.getByRole('tab', { name: 'History' }).click();
      await expect(steps(page)).toHaveText([
        'Add Motor mount · Hole 1',
        'Add Motor mount · Chamfer 1',
        'Add Motor mount · Fillet 1',
        'Set plate_h',
        'Set base_t',
      ]);
      await page.keyboard.press('Control+Z');
      await expect(feature(page, 'motor_mount.hole_1')).toHaveCount(0);
      await expect(feature(page, 'motor_mount.chamfer_1')).toHaveCount(1);
      expect(errors).toEqual([]);
    });

    test('a cut that takes nothing away is brought into view with its warning (F-101)', async ({ page }) => {
      const { errors } = await openGearbox(page);
      await page.evaluate(() =>
        window.__acwMockCore?.invoke('edit_call', {
          tool: 'add_sketch',
          input: { part: 'motor_mount', id: 'pocket', intent: 'A pocket for the cable', on: { face: 'base.end' }, entities: [{ id: 'c', circle: { centre_mm: [0, 0], d_mm: 10 } }] },
          label: 'Add motor_mount.pocket',
          based_on: 0,
        }),
      );
      await feature(page, 'motor_mount.pocket').click();
      await button(page, 'Extrude').click();
      const extrude = form(page, 'Extrude');
      await extrude.getByLabel('Distance').fill('2');
      await extrude.getByLabel('Operation').selectOption('cut');
      // The project panel is folded away: nothing else would say it.
      await page.locator('[aria-label="Minimize the project panel"], [title="Minimize the project panel"]').first().click();
      await add(page, 'Extrude').click();
      await expect(extrude).toHaveCount(0);
      await expect(panel(page).getByText('takes nothing away')).toBeInViewport();
      expect(errors).toEqual([]);
    });

    test('a sketch from the tree is extruded, revolved and lofted (F-101)', async ({ page }) => {
      const { errors } = await openGearbox(page);
      // A second sketch, on the plate's top, which is the AI's to draw for now.
      await page.evaluate(() =>
        window.__acwMockCore?.invoke('edit_call', {
          tool: 'add_sketch',
          input: { part: 'motor_mount', id: 'pocket', intent: 'A pocket for the cable', on: { face: 'base.end' }, entities: [{ id: 'c', circle: { centre_mm: [0, 0], d_mm: 10 } }] },
          label: 'Add motor_mount.pocket',
          based_on: 0,
        }),
      );
      await expect(feature(page, 'motor_mount.pocket')).toBeVisible();

      // The sketch picked in the tree is the one the form opens with.
      await feature(page, 'motor_mount.pocket').click();
      await button(page, 'Extrude').click();
      const extrude = form(page, 'Extrude');
      await expect(extrude.getByLabel('Sketch')).toHaveValue('pocket');
      await expect(extrude.getByLabel('Distance')).toBeFocused();
      await extrude.getByLabel('Distance').fill('2');
      // A part has one body, so a new one is not on offer once it is there.
      await expect(extrude.getByLabel('Operation').locator('option')).toHaveText(['Choose…', 'Add to the body', 'Cut from the body', 'Keep the overlap']);
      await extrude.getByLabel('Operation').selectOption('cut');
      await expect(extrude).toContainText('To cut into the part, choose Backward.');
      await extrude.getByLabel('Direction').selectOption({ label: 'Backward' });
      await expect(extrude).not.toContainText('To cut into the part');
      await add(page, 'Extrude').click();
      await expect(extrude).toHaveCount(0);

      // A click in the tree fills the field of an open form.
      await button(page, 'Revolve').click();
      const revolve = form(page, 'Revolve');
      await expect(revolve.getByLabel('Sketch')).toHaveValue('');
      await expect(revolve).toContainText('Pick a sketch, here or in the project tree.');
      await feature(page, 'motor_mount.outline').click();
      await expect(revolve.getByLabel('Sketch')).toHaveValue('outline');
      await revolve.getByLabel('Operation').selectOption('add');
      await revolve.getByRole('combobox', { name: 'Axis' }).selectOption('Y: front to back');
      await revolve.getByLabel('Other way round').check();
      await revolve.getByLabel('Angle').fill('90');
      await add(page, 'Revolve').click();
      await expect(revolve).toHaveCount(0);

      // The same from an edge in the view, as the axis.
      await button(page, 'Revolve').click();
      await feature(page, 'motor_mount.pocket').click();
      await clickAt(page, RIGHT_EDGE);
      await expect(revolve.getByLabel('Sketch')).toHaveValue('pocket');
      await expect(revolve.getByRole('combobox', { name: 'Axis' })).toHaveValue('picked');
      await revolve.getByLabel('Operation').selectOption('cut');
      await add(page, 'Revolve').click();
      await expect(revolve).toHaveCount(0);

      // A loft runs through its sketches in the order they were picked.
      await button(page, 'Loft').click();
      const loft = form(page, 'Loft');
      await feature(page, 'motor_mount.pocket').click();
      await expect(loft.getByLabel('pocket')).toBeChecked();
      // A feature that is no sketch does not go in.
      await feature(page, 'motor_mount.base').click();
      await expect(loft).toContainText('Base does not go in here.');
      await loft.getByLabel('Operation').selectOption('add');
      await expect(add(page, 'Loft')).toBeDisabled();
      await feature(page, 'motor_mount.outline').click();
      await expect(loft).not.toContainText('does not go in here');
      await add(page, 'Loft').click();
      await expect(loft).toHaveCount(0);

      const part = 'motor_mount';
      expect((await edits(page)).slice(1)).toEqual([
        {
          tool: 'add_extrude',
          input: { part, id: 'extrude_1', intent: 'Extrude', profile: 'pocket', distance_mm: 2, operation: 'cut', direction: 'reverse' },
        },
        {
          tool: 'add_revolve',
          input: { part, id: 'revolve_1', intent: 'Revolve', profile: 'outline', axis: { axis: 'Y', reverse: true }, operation: 'add', angle_deg: 90 },
        },
        {
          tool: 'add_revolve',
          input: { part, id: 'revolve_2', intent: 'Revolve', profile: 'pocket', axis: { edge: RIGHT }, operation: 'cut' },
        },
        { tool: 'add_loft', input: { part, id: 'loft_1', intent: 'Loft', profiles: ['pocket', 'outline'], operation: 'add' } },
      ]);
      expect(errors).toEqual([]);
    });

    test('a hole is repeated in a line and around an axis, and mirrored (F-101)', async ({ page }) => {
      const { errors } = await openGearbox(page);
      await feature(page, 'motor_mount.bolt_holes').click();
      await button(page, 'Pattern').click();
      const pattern = form(page, 'Pattern');
      await expect(pattern.getByLabel('Bolt holes')).toBeChecked();
      // A pattern copies no fillet, and the form says so.
      await feature(page, 'motor_mount.corners').click();
      await expect(pattern).toContainText('Corners does not go in here.');
      await expect(pattern.getByLabel('Bolt holes')).toBeChecked();
      await pattern.getByLabel('Direction').selectOption('X');
      await pattern.getByLabel('Count, with the original').fill('3');
      await pattern.getByLabel('Spacing').fill('8');
      await add(page, 'Pattern').click();
      await expect(pattern).toHaveCount(0);

      // Around an edge, with the features kept from the other kind.
      await feature(page, 'motor_mount.bolt_holes').click();
      await button(page, 'Pattern').click();
      await pattern.getByRole('radio', { name: 'Around an axis' }).check();
      await expect(pattern.getByLabel('Bolt holes')).toBeChecked();
      await clickAt(page, FRONT_EDGE);
      await expect(pattern.getByRole('combobox', { name: 'Axis' })).toHaveValue('picked');
      await pattern.getByLabel('Count, with the original').fill('4');
      await add(page, 'Pattern').click();
      await expect(pattern).toHaveCount(0);

      await button(page, 'Mirror').click();
      const mirror = form(page, 'Mirror');
      // The feature just added is picked, so it is in. A click in the tree takes it out again.
      await expect(mirror.getByLabel('Pattern 2')).toBeChecked();
      await feature(page, 'motor_mount.pattern_1').click();
      await feature(page, 'motor_mount.pattern_2').click();
      await expect(mirror.getByLabel('Pattern 2')).not.toBeChecked();
      await mirror.getByLabel('Mirror plane').selectOption('YZ');
      await mirror.getByLabel('Offset').fill('30');
      await add(page, 'Mirror').click();
      await expect(mirror).toHaveCount(0);

      const part = 'motor_mount';
      expect(await edits(page)).toEqual([
        {
          tool: 'add_pattern',
          input: { part, id: 'pattern_1', intent: 'Pattern', features: ['bolt_holes'], linear: { direction: { axis: 'X' }, count: 3, spacing_mm: 8 } },
        },
        {
          tool: 'add_pattern',
          input: { part, id: 'pattern_2', intent: 'Pattern', features: ['bolt_holes'], polar: { axis: { edge: FRONT }, count: 4 } },
        },
        {
          tool: 'add_mirror',
          input: { part, id: 'mirror_1', intent: 'Mirror', features: ['pattern_1'], plane: { plane: 'YZ', offset_mm: 30 } },
        },
      ]);
      expect(errors).toEqual([]);
    });
  });
}

test('the bar and the right-click menu send the same call for the same pick (AC-23)', async ({ page }) => {
  await openGearbox(page);
  await clickAt(page, RIGHT_EDGE, { button: 'right' });
  await page.getByRole('menuitem', { name: 'Fillet…' }).click();
  await form(page, 'Fillet').getByLabel('Radius').fill('2');
  await page.keyboard.press('Enter');
  await expect(feature(page, 'motor_mount.fillet_1')).toBeVisible();
  await page.keyboard.press('Control+Z');
  await expect(feature(page, 'motor_mount.fillet_1')).toHaveCount(0);

  await clickAt(page, RIGHT_EDGE);
  await button(page, 'Fillet').click();
  await form(page, 'Fillet').getByLabel('Radius').fill('2');
  await page.keyboard.press('Enter');
  await expect(feature(page, 'motor_mount.fillet_1')).toBeVisible();
  const [menu, fromBar] = await edits(page);
  expect(fromBar).toEqual(menu);
});

test('a refused call stays in the form with the reason, and a form can be left (F-214)', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await clickAt(page, RIGHT_EDGE);
  await button(page, 'Fillet').click();
  const fillet = form(page, 'Fillet');
  await fillet.getByLabel('Name').fill('corners');
  await fillet.getByLabel('Radius').fill('2');
  await add(page, 'Fillet').click();
  const refusal = fillet.getByRole('status').filter({ hasText: 'Corners' });
  await expect(refusal).toBeVisible();
  // Another input is another call, so the refusal goes.
  await fillet.getByLabel('Name').fill('rounded');
  await expect(refusal).toHaveCount(0);

  // The right-click menu's form takes the place of the bar's.
  await clickAt(page, RIGHT_EDGE, { button: 'right' });
  await page.getByRole('menuitem', { name: 'Chamfer…' }).click();
  await expect(form(page, 'Chamfer')).toBeVisible();
  await expect(fillet).toHaveCount(0);
  await expect(button(page, 'Fillet')).toHaveAttribute('aria-pressed', 'false');
  await page.keyboard.press('Escape');
  await expect(form(page, 'Chamfer')).toHaveCount(0);

  // Escape closes a form, also from the view; so does its own button, and Cancel.
  await button(page, 'Hole').click();
  await clickAt(page, TOP);
  await page.keyboard.press('Escape');
  await expect(form(page, 'Hole')).toHaveCount(0);
  await button(page, 'Hole').click();
  await button(page, 'Hole').click();
  await expect(form(page, 'Hole')).toHaveCount(0);
  await button(page, 'Mirror').click();
  await form(page, 'Mirror').getByRole('button', { name: 'Cancel' }).click();
  await expect(form(page, 'Mirror')).toHaveCount(0);
  expect((await edits(page)).length).toBe(1);
  expect(errors).toEqual([]);
});

test('no other form opens while a call is under way, and its answer closes only its own (AD-16)', async ({ page }) => {
  const { errors } = await openGearbox(page);
  const hold = () => page.evaluateHandle(() => window.__acwMockCore!.hold('edit_call'));
  const answer = await hold();
  await clickAt(page, RIGHT_EDGE);
  await button(page, 'Fillet').click();
  const fillet = form(page, 'Fillet');
  await fillet.getByLabel('Radius').fill('2');
  await page.keyboard.press('Enter');
  for (const name of BUTTONS) await expect(button(page, name)).toBeDisabled();
  await expectReason(button(page, 'Hole'), 'The last change is still being made. Wait for it.');
  await clickAt(page, RIGHT_EDGE, { button: 'right' });
  await expect(page.getByRole('menuitem', { name: 'Chamfer…' })).toBeDisabled();
  await page.keyboard.press('Escape');
  // The form cannot be left before the answer, which closes it.
  await page.keyboard.press('Escape');
  await expect(fillet).toBeVisible();
  await answer.evaluate((go) => go());
  await expect(fillet).toHaveCount(0);
  await expect(button(page, 'Hole')).toBeEnabled();
  await expect(feature(page, 'motor_mount.fillet_1')).toBeVisible();

  // Another mode leaves the form at once. The answer then finds it gone.
  await button(page, 'Mirror').click();
  await form(page, 'Mirror').getByLabel('Bolt holes').check();
  await form(page, 'Mirror').getByLabel('Mirror plane').selectOption('YZ');
  const late = await hold();
  await add(page, 'Mirror').click();
  const modes = page.getByRole('navigation', { name: 'Mode' });
  await modes.getByRole('button', { name: 'Print prep' }).click();
  await modes.getByRole('button', { name: 'Design' }).click();
  await expect(form(page, 'Mirror')).toHaveCount(0);
  await expect(button(page, 'Hole')).toBeDisabled();
  await late.evaluate((go) => go());
  await expect(feature(page, 'motor_mount.mirror_1')).toBeVisible();
  await button(page, 'Hole').click();
  await expect(form(page, 'Hole')).toBeVisible();
  expect(errors).toEqual([]);
});

test('an open form follows the model and the part it works on (F-107, F-214)', async ({ page }) => {
  const { errors } = await openGearbox(page);
  // A sketch that an undo takes away goes from the form, and a redo brings it back.
  await page.evaluate(() =>
    window.__acwMockCore?.invoke('edit_call', {
      tool: 'add_sketch',
      input: { part: 'motor_mount', id: 'rib', intent: 'A rib across the plate', on: { face: 'base.end' }, entities: [{ id: 'c', circle: { centre_mm: [0, 0], d_mm: 10 } }] },
      label: 'Add motor_mount.rib',
      based_on: 0,
    }),
  );
  await feature(page, 'motor_mount.rib').click();
  await button(page, 'Extrude').click();
  const extrude = form(page, 'Extrude');
  await expect(extrude.getByLabel('Operation').getByRole('option')).toHaveText(['Choose…', 'Add to the body', 'Cut from the body', 'Keep the overlap']);
  await extrude.getByLabel('Distance').fill('2');
  await extrude.getByLabel('Operation').selectOption('add');
  await expect(extrude.getByLabel('Sketch')).toHaveValue('rib');
  await expect(add(page, 'Extrude')).toBeEnabled();
  await page.locator('[data-action="edit.undo"]').click();
  await expect(feature(page, 'motor_mount.rib')).toHaveCount(0);
  await expect(extrude.getByLabel('Sketch')).toHaveValue('');
  await expect(add(page, 'Extrude')).toBeDisabled();
  await page.locator('[data-action="edit.redo"]').click();
  await expect(extrude.getByLabel('Sketch')).toHaveValue('rib');
  await expect(add(page, 'Extrude')).toBeEnabled();

  // A refusal on one part is not about a feature of that name on another.
  await page.locator('[data-action="selection.part.spur_gear"]').click();
  await expect(feature(page, 'spur_gear.lightening')).toHaveCount(1);
  await clickAt(page, RIGHT_EDGE);
  await button(page, 'Fillet').click();
  const fillet = form(page, 'Fillet');
  await fillet.getByLabel('Name').fill('lightening');
  await fillet.getByLabel('Radius').fill('2 +');
  await add(page, 'Fillet').click();
  await expect(fillet.getByRole('status').filter({ hasText: 'radius_mm does not evaluate' })).toBeVisible();
  await fillet.getByLabel('Part').selectOption('spur_gear');
  await expect(fillet.getByRole('status').filter({ hasText: 'radius_mm does not evaluate' })).toHaveCount(0);
  await expect(fillet.getByLabel('Radius')).toHaveValue('2 +');
  await expect(fillet.getByLabel('Name')).toHaveValue('lightening');
  expect(errors).toEqual([]);
});

test('the keyboard chooses the part and stays there, and Escape in an input method is not the form\'s', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await button(page, 'Mirror').click();
  const mirror = form(page, 'Mirror');
  const part = mirror.getByLabel('Part');
  await part.focus();
  await part.selectOption('motor_mount');
  await expect(mirror.getByLabel('Why')).toBeVisible();
  await expect(part).toBeFocused();

  await mirror.getByLabel('Why').focus();
  await page.evaluate(() => document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', isComposing: true, bubbles: true, cancelable: true })));
  await expect(mirror).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(mirror).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('the bar locks while the assistant builds and while its change waits (AD-16, F-205)', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await clickAt(page, RIGHT_EDGE);
  await button(page, 'Fillet').click();
  await form(page, 'Fillet').getByLabel('Radius').fill('2');
  await page.evaluate(() => {
    const call = (tool: string, input: unknown) => ({ id: tool, tool, input, state: 'ok' as const, code: null, detail: null, result: null });
    const plan = {
      summary: 'A thicker base plate',
      steps: ['Make the base 5 mm thick'],
      assertions: [{ id: 'thick', kind: 'size', part: 'motor_mount', axis: 'Z', min_mm: 4.9, max_mm: 5.1 }],
    };
    for (const reply of [
      { pieces: ['Here is the plan.'], calls: [call('submit_plan', plan)] },
      { pieces: ['Building.'], calls: [call('set_parameter', { name: 'base_t', value: '5 mm' })] },
    ]) {
      window.__acwMockCore?.scriptReply(reply);
    }
  });
  const end = await heldReply(page, { pieces: ['Done.'] });
  const assistant = page.getByRole('complementary', { name: 'Assistant', exact: true });
  await assistant.getByRole('textbox').first().fill('Make the base thicker.');
  await page.keyboard.press('Enter');
  await assistant.getByRole('button', { name: 'Approve and build' }).click();
  await expectReason(button(page, 'Hole'), 'The assistant is at work. Wait for it, or stop it first.');
  await expect(button(page, 'Hole')).toBeDisabled();

  await end();
  await expect(canvas(page)).toHaveAttribute('data-ghost', '1');
  for (const name of BUTTONS) await expect(button(page, name)).toBeDisabled();
  await expectReason(button(page, 'Hole'), 'Accept or reject the preview first.');
  // An open form keeps what is in it, and waits too.
  await expect(add(page, 'Fillet')).toBeDisabled();
  await expect(form(page, 'Fillet')).toContainText('Accept or reject the preview first.');
  await assistant.getByRole('button', { name: 'Accept' }).first().click();
  await expect(button(page, 'Hole')).toBeEnabled();
  await add(page, 'Fillet').click();
  await expect(feature(page, 'motor_mount.fillet_1')).toBeVisible();
  expect(errors).toEqual([]);
});

test('the bar is Design\'s alone, and its actions are in the palette (NF-20)', async ({ page }) => {
  const { errors } = await openGearbox(page);
  await button(page, 'Mirror').click();
  await page.getByRole('navigation', { name: 'Mode' }).getByRole('button', { name: 'Print prep' }).click();
  await expect(bar(page)).toHaveCount(0);
  await expect(form(page, 'Mirror')).toHaveCount(0);

  await page.keyboard.press('Control+K');
  const palette = page.getByRole('dialog', { name: 'Command palette' });
  await palette.getByRole('combobox').fill('extrude');
  await expect(palette.getByRole('option')).toHaveText([
    /^Extrude:/,
    /^Sketch:/,
    /^Base\s*extrude in Motor mount\s*$/,
    /^Blank\s*extrude in Spur gear\s*$/,
  ]);
  await page.keyboard.press('Enter');
  await expect(bar(page)).toBeVisible();
  await expect(form(page, 'Extrude')).toBeVisible();
  expect(errors).toEqual([]);
});

test('the bar needs a project with a part, and fits the window in both languages (NF-19)', async ({ page }) => {
  const { errors } = await open(page);
  await expect(bar(page)).toHaveCount(0);
  await page.evaluate(() => window.__acwMockCore?.pickFolder('/projects/gearbox'));
  await panel(page).getByRole('button', { name: 'Open project…' }).click();
  await expect(canvas(page)).toHaveAttribute('data-bodies', '2');
  const oneRow = async (name: string) => {
    const box = await page.getByRole('toolbar', { name }).boundingBox();
    const views = await page.locator('[data-action="viewport.views"]').boundingBox();
    expect(box!.height).toBeLessThan(60);
    expect(box!.x + box!.width).toBeLessThanOrEqual(views!.x);
  };
  await oneRow('Design tools');
  await page.keyboard.press('Control+K');
  await page.getByRole('dialog', { name: 'Command palette' }).getByRole('combobox').fill('Deutsch');
  await page.keyboard.press('Enter');
  await oneRow('Konstruktionswerkzeuge');
  // The view menu's longest name takes the most room beside it.
  await page.keyboard.press('Escape');
  await page.keyboard.press('3');
  await expect(page.locator('[data-action="viewport.views"]')).toHaveText('Ansicht: Rechts');
  await oneRow('Konstruktionswerkzeuge');
  // The font is the system's, and DejaVu Sans is the widest one it may be.
  await page.evaluate(() => document.body.style.setProperty('font-family', "'DejaVu Sans'"));
  await oneRow('Konstruktionswerkzeuge');
  expect(errors).toEqual([]);
});
