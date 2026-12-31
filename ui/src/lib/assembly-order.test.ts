import { afterEach, describe, expect, it } from 'vitest';
import { NO_ORDER, orderDetail, orderDrawing, orderKey, orderLabel, orderLine, orderSummary, toggleOrder } from './assembly-order';
import type { AssemblyOrderView, CollisionSide, Unreachable } from './core';
import { setLocale } from './i18n/index.svelte';
import { View } from './view.svelte';
import type { Stand } from './viewport/stands';

const side = (place: string, item: string | null = null, body: string | null = item === null ? 'main' : null): CollisionSide => ({ place, part: place, item, body, faces: [] });
const screw: Unreachable = {
  kind: 'screw',
  what: side('clamp', 'screws[a]'),
  by: [side('tray'), side('tray', null, 'deck')],
  way: null,
  tool: { from_mm: [28, 0, 13], at_mm: [28, 0, 27], free_mm: 13.35, needs_mm: 57.2 },
};
const motor: Unreachable = { kind: 'part', what: { ...side('motor'), body: null }, by: [side('pod')], way: [0, 0, 1], tool: null };
const view = (change: Partial<AssemblyOrderView>): AssemblyOrderView => ({ ...NO_ORDER, state: 'checked', part_count: 4, ...change });

afterEach(() => setLocale('en'));

describe('the words of a finding', () => {
  it('names what is stuck, each thing in its way once, and how far the tool gets', () => {
    expect(orderLabel(screw)).toBe('No key reaches this screw');
    expect(orderDetail(screw)).toBe('Screws a in Clamp: blocked by Tray after 13.35 mm, and the key needs 57.20 mm');
    expect(orderDetail({ ...screw, kind: 'insert' })).toContain('and the iron needs 57.20 mm');
    expect(orderLine(motor)).toBe('This part cannot be put in. Motor: blocked by Pod, whichever straight line it takes.');
    setLocale('de');
    expect(orderLabel(screw)).toBe('Kein Schlüssel erreicht diese Schraube');
    expect(orderDetail(screw)).toBe('Screws a in Clamp: nach 13,35 mm durch Tray versperrt, und der Schlüssel braucht 57,20 mm');
  });

  it('keeps its name when something else is in the way', () => {
    const other: Unreachable = { ...screw, by: [motor.what] };
    expect(orderKey(other)).toBe(orderKey(screw));
    expect(orderKey({ ...screw, what: side('clamp', 'screws[b]') })).not.toBe(orderKey(screw));
  });
});

describe('the assembly as a whole', () => {
  it('says what was looked at when nothing is stuck', () => {
    expect(orderSummary(view({}))).toEqual({ status: 'pass', detail: 'Every part has a straight way in.' });
    expect(orderSummary(view({ screw_count: 1, insert_count: 2 })).detail).toBe(
      'A key reaches the screw. The soldering iron reaches all 2 heat inserts. Every part has a straight way in.',
    );
  });

  it('never says that all is well while something is open', () => {
    expect(orderSummary(view({ state: 'checking', waits: true }))).toEqual({ status: 'none', detail: 'Looking how the parts go together…' });
    expect(orderSummary(view({ not_looked_at: [{ places: ['tray'], message: 'does not rebuild' }] })).status).toBe('none');
  });

  it('counts what is stuck by its kind, as a warning', () => {
    const more = { ...screw, what: side('lid', 'screws[a]') };
    expect(orderSummary(view({ findings: [motor, screw, more] }))).toEqual({ status: 'warn', detail: '2 screws out of reach. 1 part without a way in.' });
  });
});

describe('a finding in the view', () => {
  const stand = (key: string, place: string, name: string, standard = false): Stand => ({ key, handle: key, part: place, place, pose: null, faces: [[name]], standard });
  const STANDS = [stand('c', 'clamp', 'body.end'), stand('s', 'clamp', 'screws[a].top', true), stand('t', 'tray', 'deck.end'), stand('m', 'motor', 'can.end'), stand('w', 'motor', 'wires[a].top', true), stand('p', 'pod', 'body.end')];

  it('shows the way of the key to what stops it', () => {
    const drawing = orderDrawing(screw, STANDS);
    expect(drawing).toMatchObject({ kind: 'close', things: [new Set(['s']), new Set(['t'])], solid: true, gap: [[28, 0, 13], [28, 0, 27]], at: [28, 0, 27], shape: null });
  });

  it('shows a part with all that is in it, without a ring', () => {
    expect(orderDrawing(motor, STANDS)).toMatchObject({ things: [new Set(['m', 'w']), new Set(['p'])], gap: null, at: null });
  });

  it('turns to Assemble mode with everything it names in view, and ends when it is asked for again', () => {
    const shown = new View();
    shown.apart = 1;
    shown.setHidden(['clamp', 'tray', 'nose'], true);
    toggleOrder(shown, screw);
    expect(shown).toMatchObject({ mode: 'assemble', apart: null, clash: orderKey(screw) });
    expect([...shown.hidden]).toEqual(['nose']);
    toggleOrder(shown, screw);
    expect(shown.clash).toBeNull();
  });
});
