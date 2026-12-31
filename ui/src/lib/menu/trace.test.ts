import { afterEach, describe, expect, it } from 'vitest';
import byHand from '../../../tests/traced-by-hand.json';
import { mockSheet } from '../core/mock-imports';
import type { Blueprint, BlueprintView, EditResult, FeatureView, PartView, TraceEdge, TraceView } from '../core/types';
import { setLocale } from '../i18n/index.svelte';
import {
  bodyCall,
  bodyLines,
  clicked,
  edgesOn,
  farthest,
  hasOutline,
  inOrder,
  isTraceable,
  isUnfinished,
  lineCalls,
  lineTarget,
  MOST_POINTS,
  nearText,
  nearTexts,
  nextEdge,
  openingsOf,
  partFor,
  placedAt,
  sectionMarks,
  startBody,
  startLine,
  turnsAt,
  type BodyValues,
  type Px,
} from './trace';

afterEach(() => setLocale('en'));

const line = (edge: TraceEdge, more: Partial<TraceView> = {}): TraceView => ({
  part: 'body',
  feature: { top: 'upper_edge', bottom: 'lower_edge', side: 'side_edge', other_side: 'other_side', front: 'front_outline' }[edge],
  edge,
  blueprint: 'side_view',
  points_px: [[40, 210], [300, 175]],
  curve_mm: [[-160, 0, 10], [-50, 0, 40]],
  bodies: [],
  followed: false,
  ...more,
});
const [top, bottom, side] = [line('top'), line('bottom'), line('side', { blueprint: 'top_view' })];
const followed = (one: TraceView, off_mm = 0.02): TraceView => ({ ...one, followed: true, bodies: [{ feature: 'skin', off_mm, at_mm: [-100, 0, 20] }] });

const laid = (plane: Blueprint['plane'], more: Partial<Blueprint> = {}): BlueprintView => {
  const blueprint: Blueprint = { file: 'a.png', plane, from_px: [200, 220], to_px: [700, 220], apart_mm: 3600, full_size: true, at_mm: [0, 0], opacity_pct: 60, locked: true, ...more };
  return { id: 'side_view', blueprint, sheet: mockSheet(blueprint, 7) };
};

describe('the form that traces a line (F-700, F-101)', () => {
  it('makes the calls the core takes', () => {
    // crates/acw-app/tests/traced_body.rs runs the same calls on the real kernel.
    const target = lineTarget('', []);
    expect(lineCalls({ ...startLine('top', [], 'Side view'), points: [[40, 210], [60, 190], [300, 175]] }, target, 'side_view')).toEqual(byHand.lines[0]);
    expect(lineCalls({ ...startLine('side', [{ id: 'upper_edge' }], 'Top view'), points: [[40, 140], [300, 60]] }, { part: 'body', made: null }, 'top_view')).toEqual(byHand.lines[1]);
  });

  it('goes into a new part with a name of its own beside another body (D-03)', () => {
    const body = { id: 'body', name: 'Body' } as unknown as PartView;
    expect(lineTarget('', [body])).toEqual({ called: 'Body 2', part: 'body_2', made: { tool: 'create_part', input: { part: 'body_2' } } });
    expect(lineTarget('body', [body])).toEqual({ called: 'Body', part: 'body', made: null });
  });

  it('waits for enough points and a name', () => {
    const calls = (edge: TraceEdge, points: Px[], typed = {}) => lineCalls({ ...startLine(edge, [], 'Side view'), points, ...typed }, { part: 'body', made: null }, 'side_view');
    expect(calls('top', [[1, 1]])).toBeNull();
    expect(calls('front', [[1, 1], [2, 2]])).toBeNull();
    expect(calls('front', [[1, 1], [2, 2], [1, 3]])).not.toBeNull();
    expect(calls('top', [[1, 1], [2, 2]], { id: ' ' })).toBeNull();
    expect(startLine('top', [{ id: 'upper_edge' }, { id: 'upper_edge_2' }], '').id).toBe('upper_edge_3');
  });

  it('offers the edges the image can show, as the core takes them', () => {
    expect(edgesOn('XY', [])).toEqual(['side', 'other_side']);
    expect(edgesOn('XZ', [])).toEqual(['top', 'bottom', 'front']);
    // The body runs along X, so an image square to that is its front view.
    expect([edgesOn('XZ', [top]), edgesOn('YZ', [top])]).toEqual([['top', 'bottom'], ['front']]);
    const alongY = line('top', { curve_mm: [[0, -160, 10], [0, -50, 40]] });
    expect([edgesOn('XZ', [alongY]), edgesOn('YZ', [alongY])]).toEqual([['front'], ['top', 'bottom']]);
  });

  it('goes on with the next edge that has no line, and asks for no other side', () => {
    expect(nextEdge(['top', 'bottom', 'front'], [])).toBe('top');
    expect(nextEdge(['top', 'bottom'], [top])).toBe('bottom');
    expect(nextEdge(['top', 'bottom'], [top, bottom])).toBeNull();
    expect(nextEdge(['side', 'other_side'], [side])).toBeNull();
    expect(nextEdge(['front'], [top])).toBe('front');
    // A line that has its body is done with: the next one is for another.
    expect(nextEdge(['top', 'bottom'], [followed(top), bottom])).toBe('top');
    // So is one in the front view, which has no distance to its body.
    const outline = line('front', { followed: true });
    expect(nextEdge(['front'], [followed(top), outline])).toBe('front');
    expect(partFor([followed(top), outline], null)).toBe('');
  });

  it('puts a line beside those it belongs to', () => {
    const [empty, full] = [{ id: 'nose', features: [] }, { id: 'mount', features: [{ id: 'plate' }] }] as unknown as PartView[];
    expect(partFor([top], full!)).toBe('body');
    expect(partFor([followed(top)], empty!)).toBe('nose');
    expect([partFor([], full!), partFor([], null)]).toEqual(['', '']);
  });

  it('adds the point that was clicked, and takes one away that is there', () => {
    const points: Px[] = [[40, 210], [60, 190]];
    expect(clicked(points, [300.123, 175.06], 4, 'top')).toEqual([...points, [300.1, 175.1]]);
    expect(clicked(points, [62, 192], 4, 'top')).toEqual([[40, 210]]);
    const full = Array.from({ length: MOST_POINTS }, (_, i): Px => [i * 5, 0]);
    expect(clicked(full, [900, 100], 1, 'top')).toHaveLength(MOST_POINTS);
    // Half an outline runs as it was clicked: from point to point, or between two of them.
    const outline: Px[] = [[100, 20], [180, 60], [180, 120]];
    expect(clicked(outline, [100, 140], 4, 'front').at(-1)).toEqual([100, 140]);
    expect(clicked(outline, [140, 38], 4, 'front')).toEqual([[100, 20], [140, 38], [180, 60], [180, 120]]);
    // A flat one, whose end is near its start.
    expect(clicked([[0, 0], [100, 4]], [0, 8], 4, 'front').at(-1)).toEqual([0, 8]);
  });

  it('counts the points along the body, as the core does, however the image lies', () => {
    const points: Px[] = [[300, 175], [40, 210], [60, 190]];
    const sorted = [[40, 210], [60, 190], [300, 175]];
    expect(inOrder(points, 'top', laid('XZ'), [])).toEqual(sorted);
    expect(inOrder(points, 'top', laid('XZ', { reverse: true }), [])).toEqual([...sorted].reverse());
    // On a top view the lines of the side view say how the body runs; alone, the longer way does.
    expect(inOrder(points, 'side', laid('XY'), [top])).toEqual(sorted);
    expect(inOrder([[10, 300], [40, 10], [20, 100]], 'side', laid('XY'), [])).toEqual([[10, 300], [20, 100], [40, 10]]);
    expect(inOrder(points, 'front', laid('YZ'), [top])).toEqual(points);
    const refused = { error: { why: { kind: 'turns_round', first: 1, second: 2 } } } as unknown as EditResult;
    expect(turnsAt(refused, points, inOrder(points, 'top', laid('XZ'), []))).toEqual([1, 2]);
    expect(turnsAt(null, points, points)).toEqual([]);
  });
});

describe('the form of a body along lines (F-101)', () => {
  const lines = [top, side];
  const start = (typed: Partial<BodyValues> = {}, traces: TraceView[] = lines, features: FeatureView[] = []) => startBody(typed, traces, features, 'A smooth body along the traced lines');
  const inputOf = (typed: Partial<BodyValues>, traces: TraceView[] = lines, parameters: string[] = []) => bodyCall(start(typed, traces), 'body', traces, parameters)?.input as Record<string, unknown> | undefined;

  it('makes the call the core takes', () => {
    const typed: Partial<BodyValues> = { flat_at_mm: '2', sections: [{ name: 'Front of cockpit', at_mm: '60', shape: 'boxy' }] };
    expect([bodyCall(start(typed), 'body', lines, [])]).toEqual(byHand.body);
  });

  it('is open underneath where that is flat, and else at its end', () => {
    expect(inputOf({ flat_at_mm: '2' })).toMatchObject({ open: ['under'], wall_mm: 1.2 });
    const all = [top, bottom, side];
    expect(inputOf({}, all)).toMatchObject({ open: ['end'] });
    expect(inputOf({ flat_at_mm: '2' }, all)).not.toHaveProperty('flat_at_mm');
    expect(openingsOf(start({ open: ['under'] }, all), all).some(({ ticked }) => ticked)).toBe(false);
    expect(inputOf({ wall_mm: '' }, all)).not.toHaveProperty('open');
  });

  it('names the lines only where the tool would take others', () => {
    const all = [top, bottom, side];
    expect(inputOf({}, all)).not.toHaveProperty('lines');
    expect(inputOf({ lines: ['upper_edge', 'side_edge'], flat_at_mm: '0' }, all)).toMatchObject({ lines: ['upper_edge', 'side_edge'] });
    // Lines that have their body already can get another.
    const used = all.map((one) => followed(one));
    expect(inputOf({}, used)).toMatchObject({ lines: ['upper_edge', 'lower_edge', 'side_edge'] });
    expect(startBody({}, used, [{ id: 'body' }, { id: 'body2_hollow' }] as FeatureView[], '').id).toBe('body3');
  });

  it('waits for what it needs', () => {
    const all = [top, bottom, side];
    for (const typed of [{ lines: ['upper_edge', 'lower_edge'] }, { lines: ['side_edge'] }, { open: [] }, { from_mm: 'some' }, { id: ' ' }]) {
      expect(inputOf(typed, all), JSON.stringify(typed)).toBeUndefined();
    }
    expect(inputOf({})).toBeUndefined();
    expect([isTraceable([top]), isTraceable([top, side]), isTraceable([top, line('other_side')])]).toEqual([false, true, true]);
  });

  it('shows the body without a section until that has a name and a place', () => {
    const [tip, unnamed, nowhere, wrong] = [['Tip', '6'], ['', '4'], ['Nose', ''], ['Nose', '4 or 5']].map(([name, at_mm]) => ({ name: name!, at_mm: at_mm!, shape: '' as const }));
    expect([tip!, unnamed!, nowhere!, wrong!].map(isUnfinished)).toEqual([false, true, true, true]);
    expect(inputOf({ sections: [unnamed!, tip!, nowhere!], flat_at_mm: '2' })).toMatchObject({ sections: [{ id: 'tip', at_mm: 6 }] });
    expect(inputOf({ sections: [wrong!], flat_at_mm: '2' })).not.toHaveProperty('sections');
  });

  it('puts a section where a drawing was clicked, and names it on the line above', () => {
    const section = (name: string, at_mm: string) => ({ name, at_mm, shape: '' as const });
    const values = start({ sections: [section('Front of cockpit', '-105'), section('', '-160'), section('Tail', '20'), section('Nose', '')] });
    expect(placedAt([-61.26, 0, 300], values, lines)).toBe('-61.3');
    expect(sectionMarks(values, lines)).toEqual([
      { at_mm: [-105, 0, 25], text: 'Front of cockpit' },
      { at_mm: [-160, 0, 10], text: 'Section 2' },
    ]);
    // A blueprint from the left shows a body along Y, and its line may run backwards.
    const across = [line('top', { curve_mm: [[0, 80, 30], [0, 0, 10]] }), side];
    expect(placedAt([5, 40, 3], values, across)).toBe('40');
    expect(sectionMarks(start({ sections: [section('Seat', '40')] }, across), across)).toEqual([{ at_mm: [0, 40, 20], text: 'Seat' }]);
    expect([placedAt([5, 40, 3], values, [side]), sectionMarks(values, [side])]).toEqual([null, []]);
  });

  it('takes the other fields as they are typed', () => {
    const typed: Partial<BodyValues> = { shape: 'round', wall_mm: 'wall_t', from_mm: '4', to_mm: '80,5', sections: [{ name: 'Tip', at_mm: '6', shape: '' }], open: ['start', 'end'] };
    const all = [top, bottom, side, line('front')];
    expect(inputOf(typed, all, ['wall_t'])).toMatchObject({ shape: 'round', wall_mm: { expr: 'wall_t' }, from_mm: 4, to_mm: 80.5, sections: [{ id: 'tip', at_mm: 6 }], open: ['start', 'end'] });
    expect([hasOutline(start({}, all), all), hasOutline(start(), lines)]).toEqual([true, false]);
  });

  it('says how the body runs and how near it is to each line', () => {
    const result = { ok: true, measure: { along: 'X', from_mm: 4.02, to_mm: 200, left_out_mm: 4 } } as unknown as EditResult;
    expect(bodyLines(result)).toEqual(['Runs along X from 4 to 200 mm.', 'It is 4 mm shorter than the lines: at their ends they are too near to each other for a body.']);
    expect(bodyLines({ ...result, ok: false })).toEqual([]);
    expect([nearText(0.004), nearText(0.123)]).toEqual(['< 0.01 mm', '0.12 mm']);
    const traces = [followed(top, 0.02), followed(side, 0.31), bottom];
    expect(nearTexts(traces, 'body', 'skin').map(({ line: { edge }, text }) => `${edge}: ${text}`)).toEqual(['top: 0.02 mm', 'side: 0.31 mm']);
    expect(nearTexts(traces, 'nose', 'skin')).toEqual([]);
    // One tag for each body, at the line it is farthest from.
    expect(farthest(traces, () => true)).toEqual([{ at_mm: [-100, 0, 20], text: '0.31 mm away' }]);
    expect(farthest(traces, ({ edge }) => edge === 'top').map(({ text }) => text)).toEqual(['0.02 mm away']);
    setLocale('de');
    expect(farthest(traces, () => true)[0]?.text).toBe('0,31 mm entfernt');
  });
});
