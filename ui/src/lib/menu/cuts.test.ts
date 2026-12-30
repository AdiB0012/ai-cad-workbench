import { describe, expect, it } from 'vitest';
import { addCut, cutsCall, jointsAt, middle, placesOf, planeOf, proposed, removeCut, rowsOf, turnCut, withoutJoints, type CutRow, type PartBox } from './cuts';

const box: PartBox = { min: [0, 0, 0], max: [486, 130, 32] };
const row = (id: string, at: string, more: Partial<CutRow> = {}): CutRow => ({ id, across: 'X', at, within: [], joint: null, ...more });
const at = (rows: CutRow[], made: Parameters<typeof placesOf>[1] = null) => placesOf(rows, made, ['length']);

describe('the form that moves the cuts of a part (F-803)', () => {
  it('sends the cuts a part has back as they are', () => {
    const cuts = [
      { id: 'c1', across: 'X' as const, at_mm: { expr: 'length / 2' }, joint: 'screw_flange' as const, count: 3, screw: 'M4', flip: true },
      { id: 'c2', across: 'Y' as const, at_mm: 65, within: [{ cut: 'c1', side: 'before' as const }] },
    ];
    expect(cutsCall('chassis', rowsOf(cuts), ['length'])).toEqual({ tool: 'split_part', input: { part: 'chassis', cuts } });
  });

  it('waits for the place of every cut, and makes the part whole with none', () => {
    expect(cutsCall('chassis', [row('c1', ' ')], [])).toBeNull();
    expect(cutsCall('chassis', [], [])).toEqual({ tool: 'split_part', input: { part: 'chassis', cuts: [] } });
    // A decimal comma is one too.
    expect(cutsCall('chassis', [row('c1', '243,5')], [])?.input).toMatchObject({ cuts: [{ at_mm: 243.5 }] });
  });

  it('sends only what the kind of joint takes', () => {
    const call = cutsCall('chassis', [row('c1', '243', { joint: { kind: 'lap', count: 3, screw: 'M3', flip: true } })], []);
    expect(call?.input).toEqual({ part: 'chassis', cuts: [{ id: 'c1', across: 'X', at_mm: 243, joint: 'lap', flip: true }] });
    expect(withoutJoints([row('c1', '243', { joint: { kind: 'lap' } })])).toEqual([row('c1', '243')]);
  });

  it('starts with what the app proposes', () => {
    const cuts = [{ id: 'c1', across: 'X' as const, at_mm: 243 }, { id: 'c2', across: 'Y' as const, at_mm: 65, within: [{ cut: 'c1', side: 'after' as const }] }];
    expect(proposed({ cuts })).toEqual([row('c1', '243'), row('c2', '65', { across: 'Y', within: [{ cut: 'c1', side: 'after' }] })]);
  });

  it('puts a new cut in the middle of the widest piece', () => {
    const one = addCut([], new Map(), box);
    expect(one).toEqual([row('c1', '243')]);
    const three = [row('c1', '100'), row('c3', '200')];
    expect(addCut(three, at(three), box).at(-1)).toEqual(row('c2', '343'));
    // It goes across the same axis as the last one, whatever lies across another.
    const across = [row('c1', '243'), row('c2', '40', { across: 'Y' })];
    expect(addCut(across, at(across), box).at(-1)).toMatchObject({ id: 'c3', across: 'Y', at: '85' });
    expect(middle(box, 'Z', [])).toBe(16);
  });

  it('frees a cut that was kept to one side of one that goes or turns', () => {
    const rows = [row('c1', '243'), row('c2', '65', { across: 'Y', within: [{ cut: 'c1', side: 'before' }] })];
    expect(removeCut(rows, 'c1')).toEqual([row('c2', '65', { across: 'Y' })]);
    expect(turnCut(rows, 'c1', 'Z', '16')).toEqual([row('c1', '16', { across: 'Z' }), row('c2', '65', { across: 'Y' })]);
  });

  it('knows where a cut lies: a number as it is typed, an expression as the core worked it out', () => {
    const rows = [row('c1', '243'), row('c2', 'length / 2'), row('c3', ''), row('c4', 'length')];
    expect([...at(rows)]).toEqual([['c1', 243]]);
    const made = { cuts: [{ id: 'c1', across: 'X' as const, at_mm: 200 }, { id: 'c2', across: 'X' as const, at_mm: 300 }, { id: 'c4', across: 'Y' as const, at_mm: 90 }] };
    // The place of a cut that lies across another axis now says nothing.
    expect([...at(rows, made)]).toEqual([['c1', 243], ['c2', 300]]);
  });

  it('draws a cut as far as the part and the cuts it is kept to reach', () => {
    const rows = [row('c1', '243'), row('c2', '65', { across: 'Y', within: [{ cut: 'c1', side: 'before' }] }), row('c3', '500')];
    const places = at(rows);
    expect(planeOf(rows[0]!, rows, places, box)).toEqual([[243, 0, 0], [243, 130, 0], [243, 130, 32], [243, 0, 32]]);
    expect(planeOf(rows[1]!, rows, places, box)).toEqual([[0, 65, 0], [0, 65, 32], [243, 65, 32], [243, 65, 0]]);
    expect(planeOf(rows[2]!, rows, places, box)).toBeNull();
  });

  it('finds the joints at a cut', () => {
    const joints = [{ cut: 'c1', between: ['a_1', 'a_2'] as [string, string], kind: 'pins' as const, count: 4 }];
    expect(jointsAt({ joints }, 'c1')).toEqual(joints);
    expect(jointsAt(null, 'c1')).toEqual([]);
  });
});
