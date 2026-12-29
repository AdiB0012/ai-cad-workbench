import { beforeEach, describe, expect, it } from 'vitest';
import { createMockCore } from './core/mock';
import { CoreState } from './core-state.svelte';
import { inspected, placesCheck } from './inspector';
import { whyNotApart } from './layout-actions';
import { View } from './view.svelte';

async function start(folder: string) {
  const state = new CoreState(createMockCore());
  await state.start();
  await state.run('project_open', { folder });
  const view = new View();
  view.mode = 'assemble';
  return { state, view };
}

let car: Awaited<ReturnType<typeof start>>;
beforeEach(async () => (car = await start('/projects/buggy')));

const select = async (part: string) => {
  expect(await car.state.selectTarget({ part: { part } }, false)).toBe(true);
  car.view.formLast = false;
};

describe('inspected', () => {
  it('shows a part at the place that was picked, else at its first', async () => {
    const { state, view } = car;
    expect(inspected(state, view)).toBeNull();
    await select('wheel');
    expect(inspected(state, view)?.title).toBe('wheel_fl');
    view.pickedPlace = 'wheel_rr';
    expect(inspected(state, view)).toMatchObject({ key: 'place wheel_rr', subtitle: 'Wheel on rear_axle', part: 'wheel', inputs: { edit: 'layout.place.wheel_rr' } });
    // A place of another part says nothing of this one.
    view.pickedPlace = 'nose';
    expect(inspected(state, view)?.title).toBe('wheel_fl');
  });

  it('says of a mirrored place what it mirrors and across which plane (F-111)', async () => {
    const { state, view } = car;
    expect((await state.edit('mirror_part', { part: 'nose_two', of: 'nose' }, 'Mirror'))?.ok).toBe(true);
    await select('nose_two');
    const shown = inspected(state, view);
    expect(shown?.subtitle).toBe('Part on the mirror image of Nose');
    expect(shown?.inputs?.lines).toContainEqual(['Mirrored across', 'XZ']);
  });

  it('writes numbers with their unit, and an expression as it is', async () => {
    await select('battery_tray');
    // An offset of zero says nothing.
    expect(inspected(car.state, car.view)?.inputs?.lines).toEqual([
      ['Stands on', 'middle'],
      ['Held by', 'its origin'],
      ['Offset X', '10 mm'],
      ['Offset Z', '6 mm'],
    ]);
    car.view.pickedPlace = 'wheel_fr';
    await select('wheel');
    expect(inspected(car.state, car.view)?.inputs?.lines).toContainEqual(['Offset Y', '-track_width / 2']);
  });

  it('says how much room a space has, and what stands on it (F-407)', async () => {
    const { state, view } = car;
    const space = { from_mm: [-70, -25, 4], to_mm: [70, 25, 24] };
    expect((await state.edit('set_skeleton', { name: 'battery_bay', space }, 'Add battery_bay'))?.ok).toBe(true);
    view.openLayout({ kind: 'element', name: 'battery_bay' });
    expect(inspected(state, view)).toMatchObject({ subtitle: 'Skeleton, space', result: { main: ['Room inside', '140 × 50 × 20 mm'] } });
    expect(inspected(state, view)?.inputs?.lines.slice(2, 4)).toEqual([
      ['From Z', '4 mm'],
      ['To X', '70 mm'],
    ]);
  });

  it('shows what the user turned to last: the form or the selection', async () => {
    const { state, view } = car;
    await select('nose');
    view.openLayout({ kind: 'element', name: 'rear_axle' });
    expect(inspected(state, view)?.key).toBe('element rear_axle');
    view.formLast = false;
    expect(inspected(state, view)?.key).toBe('place nose');
    view.openLayout({ kind: 'parameter', name: 'track_width' });
    expect(inspected(state, view)?.table?.rows).toEqual([
      ['wheel_fl', 'Place'],
      ['wheel_fr', 'Place'],
      ['wheel_rl', 'Place'],
      ['wheel_rr', 'Place'],
    ]);
  });

  it('takes a picked screw for the screw, and the part around it for the part', async () => {
    const { state, view } = car;
    expect(await state.selectTarget({ features: [{ part: 'motor_mount', feature: 'screws' }] }, false)).toBe(true);
    expect(inspected(state, view)).toMatchObject({ title: 'M3 × 10 screw', part: null, inputs: null, component: null });
    await select('motor_mount');
    expect(inspected(state, view)?.title).toBe('Motor mount');
  });
});

describe('placesCheck', () => {
  it('passes once every part stands somewhere, and names the ones that do not', async () => {
    expect(placesCheck(car.state)).toEqual({ status: 'pass', detail: 'Every part has its place: 13 in all', action: null });
    const { state } = await start('/projects/racer');
    expect(placesCheck(state)).toEqual({ status: 'note', detail: 'Without a place yet: Rear wing', action: 'layout.part.rear_wing' });
  });

  it('fails when a place cannot be worked out, whatever else is missing', async () => {
    const { state } = await start('/projects/racer');
    const [first, ...rest] = state.places;
    const broken = { ...first!, pose: null, error: { code: 'REF_NOT_FOUND', detail: 'gone' } };
    const core = { parts: state.parts, places: [broken, ...rest] } as unknown as CoreState;
    expect(placesCheck(core)).toMatchObject({ status: 'fail', action: `layout.place.${first!.place}` });
  });
});

describe('whyNotApart', () => {
  it('needs two pieces in view, and no change that waits', () => {
    const { state, view } = car;
    expect(whyNotApart(state, view)).toBeNull();
    const ids = state.parts.map((part) => part.id);
    view.setHidden(ids.filter((id) => id !== 'battery_tray'), true);
    // The tray and the battery in it.
    expect(whyNotApart(state, view)).toBeNull();
    view.setHidden(['chassis'], false);
    view.setHidden(['battery_tray'], true);
    expect(whyNotApart(state, view)).toBe('layout.explodeWhy');
  });
});
