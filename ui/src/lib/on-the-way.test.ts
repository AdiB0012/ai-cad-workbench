import { describe, expect, it } from 'vitest';
import type { CollisionSide, JointView, OnTheWay, OnTheWayView, PlaceView } from './core';
import type { CoreState } from './core-state.svelte';
import { movedWords, NO_WAYS, toggleWay, wayDetail, wayKey, wayLabel, wayLine, wayShown, waySummary } from './on-the-way';
import { View } from './view.svelte';

const side = (place: string, item: string | null = null, faces: string[] = []): CollisionSide => ({ place, part: place, item, body: item === null ? 'main' : null, faces });
const joint = (name: string, kind: JointView['kind']) => ({ joint: name, kind, moves: name, on: null, carries: [], in_loop_with: [], input: {}, axle: null, range: null, waits: false, error: null, intent: null }) as JointView;
const place = (name: string, shock: object | null = null) => ({ place: name, part: name, input: { part: name, on: {} }, pose: null, waits: false, error: null, intent: null, ...(shock ? { shock } : {}) }) as PlaceView;
const JOINED = { joints: [joint('steer', 'revolute'), joint('bump', 'slider'), joint('cup', 'ball')], places: [place('wheel'), place('body_shell')] };

const HIT: OnTheWay = { kind: 'hit', a: side('wheel', null, ['tyre.wall']), b: side('body_shell'), asked: [{ joint: 'bump', position: [6] }, { joint: 'steer', position: [18.25] }], at_mm: [1, 2, 3] };
const NEAR: OnTheWay = { kind: 'close', a: side('wheel'), b: side('body_shell'), asked: [{ joint: 'steer', position: [-25] }], gap_mm: 1.234, from_mm: [0, 0, 0], to_mm: [1.234, 0, 0] };
const view = (more: Partial<OnTheWayView>): OnTheWayView => ({ ...NO_WAYS, state: 'checked', moving_count: 2, ...more });
const at = (clash: string | null) => ({ clash }) as View;
const core = (more: Partial<OnTheWayView>) => ({ onTheWay: view(more) }) as CoreState;

describe('what the parts meet on the way (F-113)', () => {
  it('says where the joints are then, each in its own unit', () => {
    expect(movedWords(HIT.asked, JOINED)).toBe('bump at 6 mm and steer at 18.25°');
    expect(movedWords([{ joint: 'cup', position: [12, 0, 90] }], JOINED)).toBe('cup tilted by 12°');
    expect(movedWords([{ place: 'wheel', up_mm: -4.5 }], JOINED)).toBe('Wheel lowered by 4.5 mm');
    expect(movedWords([{ place: 'wheel', up_mm: 8 }, { joint: 'steer', position: [-0.001] }], JOINED)).toBe('Wheel lifted by 8 mm and steer at 0°');
  });

  it('names both parts, the faces and the smallest gap', () => {
    expect(wayLabel(HIT)).toBe('Collision on the way');
    expect(wayDetail(HIT, JOINED)).toBe('Wheel (tyre.wall) and Body shell, with bump at 6 mm and steer at 18.25°');
    expect(wayLine(HIT, JOINED)).toBe('Wheel and Body shell first touch with bump at 6 mm and steer at 18.25°.');
    expect(wayLabel(NEAR)).toBe('Gap 1.23 mm on the way');
    expect(wayLine(NEAR, JOINED)).toBe('Wheel and Body shell are 1.23 mm apart with steer at -25°, and never nearer.');
  });

  it('sums up the joints, and never says all is well while something is open', () => {
    expect(waySummary(view({}))).toEqual({ status: 'pass', detail: 'Nothing runs into each other while the joints move' });
    expect(waySummary(view({ clearance_mm: 2 })).detail).toContain('nothing comes nearer than 2.00 mm');
    expect(waySummary(view({ findings: [HIT, NEAR], clearance_mm: 2 }))).toEqual({ status: 'fail', detail: '1 collision while the joints move. 1 gap below 2.00 mm on the way.' });
    expect(waySummary(view({ findings: [NEAR, NEAR], clearance_mm: 2 }))).toEqual({ status: 'warn', detail: '2 gaps below 2.00 mm on the way.' });
    // Nothing found where no joint moves anything is no good sign.
    expect(waySummary(NO_WAYS)).toEqual({ status: 'none', detail: 'No joint moves a part yet, so nothing was moved' });
    expect(waySummary(view({ state: 'checking' }))).toEqual({ status: 'none', detail: 'Moving the joints through their ranges…' });
    expect(waySummary(view({ state: 'checking', findings: [HIT] })).status).toBe('fail');
    expect(waySummary(view({ not_compared: [{ places: ['wheel'], message: 'no shape' }] })).status).toBe('none');
  });

  it('keeps a name for a finding that an edit only shifts, and not for the other side', () => {
    expect(wayKey({ ...HIT, asked: [{ joint: 'bump', position: [5] }, { joint: 'steer', position: [17] }] })).toBe(wayKey(HIT));
    expect(wayKey({ ...HIT, asked: [{ joint: 'bump', position: [5] }, { joint: 'steer', position: [-17] }] })).not.toBe(wayKey(HIT));
    const shifted = { ...HIT, at_mm: [9, 9, 9] as [number, number, number] };
    expect(wayShown(core({ findings: [shifted] }), at(wayKey(HIT)))).toBe(shifted);
    expect(wayShown(core({ nearest: NEAR }), at(wayKey(NEAR)))).toBe(NEAR);
    expect(wayShown(core({}), at(wayKey(HIT)))).toBeNull();
    expect(wayShown(core({ findings: [HIT] }), at(null))).toBeNull();
  });

  it('moves the parts to a finding and puts them back', () => {
    const shown = new View();
    shown.setHidden(['wheel'], true);
    toggleWay(shown, HIT);
    expect([shown.mode, shown.clash, shown.moved]).toEqual(['assemble', wayKey(HIT), HIT.asked]);
    expect(shown.hidden.has('wheel')).toBe(false);
    toggleWay(shown, NEAR);
    expect([shown.clash, shown.moved]).toEqual([wayKey(NEAR), NEAR.asked]);
    toggleWay(shown, NEAR);
    expect([shown.clash, shown.moved]).toEqual([null, []]);
    // A hand on a slider ends the marking and leaves the joint where it is dragged.
    toggleWay(shown, HIT);
    shown.moveJoint('steer', [3]);
    expect([shown.clash, shown.moved]).toEqual([null, [{ joint: 'bump', position: [6] }, { joint: 'steer', position: [3] }]]);
  });
});
