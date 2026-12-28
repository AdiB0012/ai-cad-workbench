import { afterEach, describe, expect, it } from 'vitest';
import {
  clashDetail,
  clashDrawing,
  clashKey,
  clashLabel,
  clashLine,
  clashSummary,
  NO_COLLISIONS,
  roomDetail,
  roomLabel,
  roomStatus,
  sideName,
  toggleClash,
  touchLine,
} from './collisions';
import type { Collision, CollisionSide, CollisionsView, NoRoom, PartView, Remedy } from './core';
import { setLocale } from './i18n/index.svelte';
import { learnNames } from './names.svelte';
import { View } from './view.svelte';
import type { ParsedMesh } from './viewport/mesh';
import type { Stand } from './viewport/stands';

const side = (place: string, part: string, item: string | null = null, faces: string[] = []): CollisionSide => ({
  place,
  part,
  item,
  body: item === null ? 'main' : null,
  faces,
});
const CHASSIS = side('chassis', 'chassis', null, ['floor.side[south]']);
const WHEEL = side('wheel_fr', 'wheel', null, ['tyre.wall', 'rim.end']);

const overlap = (a: CollisionSide, b: CollisionSide, volume_mm3 = 412.62): Collision => ({
  a,
  b,
  kind: 'overlap',
  volume_mm3,
  size_mm: [12, 6, 2],
  deep_mm: 0.994,
  at_mm: [100, 20, 5],
  shape: { mesh: 'handle', pose: { rotation: [[1, 0, 0], [0, 1, 0], [0, 0, 1]], move_mm: [100, 0, 0] } },
  remedy: null,
});
const close = (a: CollisionSide, b: CollisionSide, gap_mm = 0.3): Collision => ({ a, b, kind: 'close', gap_mm, from_mm: [10, 0, 0], to_mm: [10, 0, gap_mm] });
const view = (change: Partial<CollisionsView>): CollisionsView => ({ ...NO_COLLISIONS, state: 'checked', pair_count: 4, ...change });

const MOTOR = side('motor', 'motor', 'motor');
const keptOut = (number = 0): Collision => ({
  a: MOTOR,
  b: side('chassis', 'chassis', null, ['rib.end']),
  kind: 'keep_out',
  zone: 'cables',
  number,
  volume_mm3: 60,
  size_mm: [10, 3, 2],
  deep_mm: 2,
  at_mm: [40, 0, 12],
  shape: { mesh: 'handle', pose: { rotation: [[1, 0, 0], [0, 1, 0], [0, 0, 1]], move_mm: [0, 0, 0] } },
});
const roomless = (change: Partial<NoRoom>): NoRoom => ({
  place: 'battery',
  part: 'battery',
  space: 'battery_bay',
  zone: null,
  sticks_out: true,
  out_mm: [[9.5, 9.5], [0, 0], [0, 0]],
  too_long: [{ axis: 0, needs_mm: 139, has_mm: 120 }],
  move_mm: null,
  fits_turned: false,
  ...change,
});

afterEach(() => setLocale('en'));

describe('what a finding says (F-112)', () => {
  it('names both parts with their faces, and how much of them is in the way', () => {
    const found = overlap(CHASSIS, WHEEL);
    expect(clashLabel(found)).toBe('Overlap 413 mm³');
    expect(clashDetail(found)).toBe('Chassis (floor.side[south]) and wheel_fr (tyre.wall, rim.end), 0.99 mm deep');
    expect(clashLine(found)).toBe('Chassis and wheel_fr share 413 mm³, 0.99 mm deep.');
    expect(clashLabel(close(CHASSIS, WHEEL))).toBe('Gap 0.30 mm');
    expect(clashLine(close(CHASSIS, WHEEL))).toBe('Chassis and wheel_fr are 0.30 mm apart.');
  });

  it('keeps the digits of a small overlap, and writes numbers as the language does', () => {
    expect(clashLabel(overlap(CHASSIS, WHEEL, 0.5321))).toBe('Overlap 0.532 mm³');
    setLocale('de');
    expect(clashLabel(overlap(CHASSIS, WHEEL, 12345.6))).toBe('Überschneidung 12.346 mm³');
    expect(clashLabel(close(CHASSIS, WHEEL))).toBe('Spalt 0,30 mm');
  });

  it('names a bought part with its point and its copy', () => {
    expect(sideName(side('motor_mount', 'motor_mount', 'screws[a]'))).toBe('Screws a in Motor mount');
    expect(sideName(side('mount_rear', 'motor_mount', 'feet[2]/screws[a]'))).toBe('Feet 2 · Screws a in mount_rear');
    expect(sideName(side('tray', 'tray', 'battery'))).toBe('Battery in Tray');
  });

  it('keeps its key while the same two things meet', () => {
    const found = overlap(CHASSIS, WHEEL);
    expect(clashKey(close(CHASSIS, { ...WHEEL, faces: [] }))).toBe(clashKey(found));
    expect(clashKey(overlap(CHASSIS, side('wheel_fr', 'wheel', 'bolts[a]')))).not.toBe(clashKey(found));
    expect(clashKey(overlap(CHASSIS, side('wheel_fl', 'wheel')))).not.toBe(clashKey(found));
    // Two bodies of one part may both be in the way.
    expect(clashKey(overlap(CHASSIS, { ...WHEEL, body: 'cap' }))).not.toBe(clashKey(found));
  });
});

describe('a component and the room it needs (F-404, F-407)', () => {
  const helped = (remedy: Remedy): Collision => ({ ...(overlap(CHASSIS, side('tray', 'tray', 'battery')) as Extract<Collision, { kind: 'overlap' }>), remedy });

  it('says what lies in a zone it keeps free, and what the zone is for', () => {
    expect(clashLabel(keptOut())).toBe('In the space for cables');
    expect(clashDetail(keptOut())).toBe('Chassis (rib.end) is in the space that Motor in Motor keeps free, 2.00 mm deep');
    expect(clashLine(keptOut())).toBe('Chassis is in the space that Motor in Motor keeps free for cables, 2.00 mm deep.');
    // Cables may leave it at both ends, and each end is a finding of its own.
    expect(clashKey(keptOut(1))).not.toBe(clashKey(keptOut()));
    expect(clashSummary(view({ findings: [keptOut()] }))).toEqual({ status: 'warn', detail: '1 thing in a space to keep free.' });
  });

  it('calls one that stands by itself by its own name alone', () => {
    learnNames([{ id: 'motor', name: 'Rear motor', bought: true, features: [] } as unknown as PartView], null);
    expect(sideName(MOTOR)).toBe('Rear motor');
    learnNames([], null);
  });

  it('says what would make room for one that runs into a body', () => {
    expect(clashDetail(helped({ kind: 'too_long', needs_mm: 139, has_mm: 120 }))).toBe(
      'Chassis (floor.side[south]) and Battery in Tray, 0.99 mm deep. Battery in Tray needs 139.00 mm there and has 120.00 mm: 19.00 mm too long.',
    );
    const move = helped({ kind: 'move', by_mm: [-3, 0, 1.25] });
    expect(clashLine(move)).toBe('Chassis and Battery in Tray share 413 mm³, 0.99 mm deep. Battery in Tray is free once it moves 3.00 mm along −X, 1.25 mm along +Z.');
  });

  it('names one that is too long for its space, by how much, and whether a turn helps', () => {
    const long = roomless({});
    expect([roomLabel(long), roomStatus(long)]).toEqual(['19.00 mm too long', 'fail']);
    expect(roomDetail(long)).toBe('Battery needs 139.00 mm along X, and battery_bay has 120.00 mm.');
    expect(roomDetail(roomless({ fits_turned: true }))).toBe('Battery needs 139.00 mm along X, and battery_bay has 120.00 mm. Turned by 90° about Z it fits.');
    expect(clashSummary(view({ no_room: [long] }))).toEqual({ status: 'fail', detail: '1 component without enough room.' });
  });

  it('says how far one that only stands wrong has to move, and which of its zones lacks room', () => {
    const wrong = roomless({ too_long: [], move_mm: [4, 0, 0], zone: 'connector', sticks_out: false });
    expect([roomLabel(wrong), roomStatus(wrong)]).toEqual(['Sticks out of battery_bay', 'warn']);
    expect(roomDetail(wrong)).toBe('Battery with its space for a connector is in once it moves 4.00 mm along +X.');
    expect(clashSummary(view({ no_room: [wrong] })).status).toBe('warn');
    // With its plug it is too long, and it stands too low as well.
    const low = roomless({ too_long: [{ axis: 0, needs_mm: 154, has_mm: 150 }], zone: 'connector' });
    expect([roomLabel(low), roomStatus(low)]).toEqual(['4.00 mm too long', 'fail']);
  });
});

describe('the row above the findings', () => {
  it('passes only when every pair was compared', () => {
    expect(clashSummary(view({}))).toEqual({ status: 'pass', detail: 'No two placed parts run into each other' });
    expect(clashSummary(view({ clearance_mm: 0.5 }))).toEqual({ status: 'pass', detail: 'No two placed parts run into each other, and none are nearer than 0.50 mm' });
    expect(clashSummary(view({ not_compared: [{ places: ['wheel_fr'], message: 'does not rebuild' }] })).status).toBe('none');
    expect(clashSummary(view({ state: 'checking', waiting_count: 3 }))).toEqual({ status: 'none', detail: 'Comparing the parts: 3 of 4 pairs are left…' });
    expect(clashSummary(view({ state: 'checking', waiting_parts: ['wheel'] })).detail).toBe('Waiting until the parts are rebuilt: 1…');
  });

  it('counts overlaps as failures and gaps as warnings, also while the rest is compared', () => {
    const both = view({ clearance_mm: 0.5, findings: [overlap(CHASSIS, WHEEL), close(CHASSIS, WHEEL), close(CHASSIS, WHEEL)] });
    expect(clashSummary(both)).toEqual({ status: 'fail', detail: '1 overlap. 2 gaps below 0.50 mm.' });
    expect(clashSummary({ ...both, findings: both.findings.slice(1, 2) })).toEqual({ status: 'warn', detail: '1 gap below 0.50 mm.' });
    expect(clashSummary({ ...both, state: 'checking', waiting_count: 1 })).toEqual({ status: 'fail', detail: '1 overlap. 2 gaps below 0.50 mm. Comparing the parts: 1 of 4 pairs are left…' });
  });
});

describe('the pairs that touch', () => {
  it('stand once each, however many things of them do, and only the first ones by name', () => {
    const pair = (n: number) => ({ a: CHASSIS, b: side(`p${n}`, 'pin') });
    expect(touchLine(view({}))).toBeNull();
    expect(touchLine(view({ touching: [pair(1), { ...pair(1), b: side('p1', 'pin', 'screws[a]') }, { a: CHASSIS, b: CHASSIS }] }))).toBe('Chassis and p1');
    const many = [1, 2, 3, 4, 5, 6, 7, 8].map(pair);
    expect(touchLine(view({ touching: many }))).toBe('Chassis and p1, Chassis and p2, Chassis and p3, Chassis and p4, Chassis and p5, Chassis and p6 and 2 more');
    expect(touchLine(view({ touching: many.slice(1) }))).toMatch(/Chassis and p8$/);
  });
});

describe('what the scene draws of a finding', () => {
  const stand = (key: string, place: string, faces: string[][], standard = false): Stand => ({ key, handle: key, part: place, place, pose: null, faces, standard });
  const STANDS = [
    stand('c', 'chassis', [['floor.start'], ['floor.side[south]']]),
    stand('w', 'wheel_fr', [['tyre.wall'], ['rim.end', 'rim.start']]),
    stand('s', 'wheel_fr', [['bolts[a].head'], ['bolts[a].shank'], ['bolts[b].head']], true),
    stand('n', 'wheel_fr', [['nuts[a].flat']], true),
    stand('o', 'wheel_fl', [['tyre.wall'], ['rim.end']]),
  ];
  const mesh = {} as ParsedMesh;

  it('takes the bodies at the two places, and of a bought part the one it is in', () => {
    const drawing = clashDrawing(overlap(CHASSIS, WHEEL), STANDS, mesh);
    expect(drawing.things.map((keys) => [...keys])).toEqual([['c'], ['w']]);
    expect(drawing).toMatchObject({ kind: 'overlap', gap: null, faces: [], at: [100, 20, 5], shape: { mesh, pose: { move_mm: [100, 0, 0] } } });
    expect(drawing.reach).toBeCloseTo(Math.hypot(12, 6, 2) / 2, 9);
    expect(clashDrawing(overlap(CHASSIS, side('wheel_fr', 'wheel', 'bolts[a]')), STANDS, null)).toMatchObject({ things: [new Set(['c']), new Set(['s'])], shape: null });
  });

  it('marks the faces a gap lies between, and the way across it', () => {
    const drawing = clashDrawing(close(CHASSIS, WHEEL, 0.4), STANDS, mesh);
    expect(drawing).toMatchObject({ kind: 'close', shape: null, gap: [[10, 0, 0], [10, 0, 0.4]], at: [10, 0, 0.2], reach: 0.2 });
    expect(drawing.faces).toEqual([
      { body: 'c', face: 1 },
      { body: 'w', face: 0 },
      { body: 'w', face: 1 },
    ]);
  });
});

describe('showing a finding', () => {
  it('turns to Assemble mode with both parts in view and nothing apart, and ends when it is asked for again', () => {
    const shown = new View();
    shown.apart = 1;
    shown.setHidden(['wheel', 'nose'], true);
    const found = overlap(CHASSIS, WHEEL);
    toggleClash(shown, found);
    expect(shown).toMatchObject({ mode: 'assemble', apart: null, clash: clashKey(found) });
    expect([...shown.hidden]).toEqual(['nose']);
    toggleClash(shown, found);
    expect(shown.clash).toBeNull();
    // From another mode the same button always shows it.
    toggleClash(shown, found);
    shown.mode = 'print';
    toggleClash(shown, found);
    expect(shown).toMatchObject({ mode: 'assemble', clash: clashKey(found) });
  });
});
