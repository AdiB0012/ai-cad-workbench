import { afterEach, describe, expect, it } from 'vitest';
import type { MeasuredIs, VehicleMeasure, VehicleSize } from './core';
import { setLocale } from './i18n/index.svelte';
import { vehicleRows } from './vehicle';

const at = (measure: VehicleMeasure, parameter: string, limit_mm: number, is: MeasuredIs): VehicleSize => ({ measure, parameter, limit_mm, ...is });
const known = (mm: number, off_mm: number | null, places: string[], item: string | null = null): MeasuredIs => ({ state: 'known', mm, off_mm, places, item });
const rows = (...measures: VehicleSize[]) => vehicleRows({ measures, left_out: [] }, (place) => (place.startsWith('wheel') ? 'wheel' : place));

describe('the rows of the vehicle (F-411)', () => {
  afterEach(() => setLocale('en'));

  it('say what each measures, and by how much one is outside its limit', () => {
    const [wheelbase, front, rear, clearance] = rows(
      at('wheelbase', 'wheelbase', 486, known(486, null, ['wheel_fl'])),
      at('front_track', 'track', 240, known(243.5, 3.5, ['wheel_fl', 'wheel_fr'])),
      at('rear_track', 'track', 240, known(238, -2, ['wheel_rl', 'wheel_rr'])),
      at('ground_clearance', 'ride_height', 6, known(5, -1, ['chassis'], 'screws[a]')),
    );
    expect(wheelbase).toMatchObject({ key: 'wheelbase', status: 'pass', label: 'Wheelbase', detail: '486.00 mm between the wheels, as wheelbase says', place: null });
    expect(front).toMatchObject({ status: 'warn', detail: '3.50 mm too large: 243.50 mm between the wheels, and track says 240.00 mm', place: 'wheel_fl' });
    expect(rear).toMatchObject({ status: 'warn', detail: '2.00 mm too small: 238.00 mm between the wheels, and track says 240.00 mm', place: 'wheel_rl' });
    // The lowest point is on a bought part: it is named with the part it sits in.
    expect(clearance).toMatchObject({ status: 'warn', place: 'chassis' });
    expect(clearance!.detail).toMatch(/^1\.00 mm too low: Screws a .*Chassis.* is 5\.00 mm above the ground, and ride_height asks for at least 6\.00 mm$/);
    setLocale('de');
    expect(rows(at('ground_clearance', 'ride_height', 6, known(6.4, null, ['chassis'])))[0]).toMatchObject({ label: 'Bodenfreiheit', detail: '6,40 mm bis zum Boden, und ride_height verlangt mindestens 6,00 mm' });
  });

  it('say in one row what waits for wheels, and nothing while no part stands anywhere', () => {
    const waiting = rows(at('wheelbase', 'wheelbase', 486, { state: 'no_wheels' }), at('front_track', 'track', 240, { state: 'no_wheels' }), at('ground_clearance', 'ride_height', 6, { state: 'checking' }));
    expect(waiting).toMatchObject([
      { key: 'ground_clearance', status: 'none', detail: 'Measured as soon as the parts are rebuilt…' },
      { key: 'no_wheels', status: 'none', label: 'Wheelbase, Front track width', detail: 'Measured once wheels stand on both axles' },
    ]);
    expect(rows(at('wheelbase', 'wheelbase', 486, { state: 'nothing' }))).toEqual([]);
  });

  it('name the parts that count in no measure', () => {
    const measures = [at('ground_clearance', 'ride_height', 6, known(6, null, ['chassis']))];
    const said = vehicleRows({ measures, left_out: ['nose'] }, (place) => place);
    expect(said.at(-1)).toMatchObject({ key: 'left_out', status: 'none', detail: 'The app cannot tell where they stand: Nose' });
  });
});
