import { describe, expect, it } from 'vitest';
import { filled, reportOf, standIns, untried, withImplied, type Answers } from './calibration';

const none: Answers = Array<null>(8).fill(null);
const answers = (...given: Answers): Answers => [...given, ...none].slice(0, 8);

describe('the answers on the coupon (F-501)', () => {
  it('fills in the wider holes once a piece wobbles, and the tighter ones once it does not go in', () => {
    // The coupon of 2026-12-26: three answers say it all (ACW-230).
    expect(withImplied(answers('no_fit', 'sliding', 'loose'))).toEqual(['no_fit', 'sliding', ...Array(6).fill('loose')]);
    expect(withImplied(answers(null, null, 'no_fit', 'press'))).toEqual(['no_fit', 'no_fit', 'no_fit', 'press', null, null, null, null]);
  });

  it('keeps an answer the user gave, also one that contradicts another', () => {
    const mixed = withImplied(answers('no_fit', 'loose', null, 'press'));
    expect(mixed).toEqual(['no_fit', 'loose', 'loose', 'press', 'loose', 'loose', 'loose', 'loose']);
  });

  it('leaves out a column nobody answered, and waits for one that is half full', () => {
    const peg = answers('no_fit', 'sliding', 'loose');
    expect([none, answers('press'), peg].map(filled)).toEqual(['empty', 'partly', 'full']);
    expect(reportOf({ peg: none, steel: none })).toBeNull();
    expect(reportOf({ peg, steel: answers('press') })).toBeNull();
    expect(reportOf({ peg, steel: none })).toEqual({ peg: withImplied(peg) });
    expect(reportOf({ peg: none, steel: peg })).toEqual({ steel: withImplied(peg) });
  });
});

describe('what a table still waits for (ACW-230)', () => {
  it('names the piece whose values are not decided yet', () => {
    const table = (not_measured: Parameters<typeof untried>[0]['not_measured'], calibrated = true) => ({ calibrated, not_measured });
    expect(untried(table({ press: 'between_holes', hole_shrink: 'peg_room' }))).toEqual(['steel']);
    expect(untried(table({ press: 'default', sliding: 'default', loose: 'default' }))).toEqual(['peg']);
    expect(untried(table({ press: 'between_holes' }))).toEqual([]);
    expect(untried(table({}, false))).toEqual([]);
  });

  it('lists what stands in, each once', () => {
    expect(standIns({ not_measured: { hole_shrink: 'peg_room', press: 'between_holes', sliding: 'between_holes' } })).toEqual([
      'between_holes',
      'peg_room',
    ]);
  });
});
