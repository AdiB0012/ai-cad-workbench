import { beforeEach, describe, expect, it } from 'vitest';
import { skeletonMarks } from './assembly';
import type { InputValue, InterfaceView } from './core';
import { createMockCore } from './core/mock';
import { CoreState } from './core-state.svelte';
import { inspected } from './inspector';
import { freeHole, interfaceCall, interfaceEdit, interfaceFields, interfaceWord, outlineWord } from './interfaces';
import { View } from './view.svelte';

const view = (input: Record<string, InputValue>): InterfaceView => ({ name: 'deck_mount', input, holes: [], taken: [], error: null, intent: null });

const SCREWS = view({
  on: { skeleton: 'deck' },
  at_mm: [{ expr: '155 mm - wheelbase / 2' }, 0],
  turn_deg: 90,
  holes: [
    { id: 'a', at_mm: [-15, 10] },
    { id: 'b', at_mm: [15, { expr: 'gap' }] },
  ],
  joint: { kind: 'screws', size: 'M3', into: 'heat_insert' },
  outline: { length_mm: 40, width_mm: 30, corner_radius_mm: 3 },
});
const PINS = view({
  on: { skeleton: 'nose_plane' },
  holes: [{ id: 'a', at_mm: [0, 0] }],
  joint: { kind: 'pins', diameter_mm: 4, length_mm: 8, fit: 'sliding' },
  outline: { d_mm: 20 },
});

describe('the interface form (F-118)', () => {
  it('sends the interface back as it is when nothing changed', () => {
    for (const shared of [SCREWS, PINS]) {
      const call = interfaceEdit(interfaceCall(interfaceFields(shared, 'floor')), shared);
      expect(call).toEqual({ name: 'deck_mount', ...shared.input });
    }
  });

  it('starts a new one with one hole in the middle and waits for the screw', () => {
    const fields = { ...interfaceFields(null, 'floor'), name: ' tail ' };
    expect(interfaceCall(fields)).toBeNull();
    expect(interfaceCall({ ...fields, size: 'M3' })).toEqual({
      name: 'tail',
      on: { skeleton: 'floor' },
      holes: [{ id: 'a', at_mm: [0, 0] }],
      joint: { kind: 'screws', size: 'M3', into: 'heat_insert' },
    });
    // Without holes and outline there is nothing to share.
    expect(interfaceCall({ ...fields, holes: [] })).toBeNull();
    expect(interfaceCall({ ...fields, holes: [], outline: 'circle', round: '12,5' })).toEqual({
      name: 'tail',
      on: { skeleton: 'floor' },
      outline: { d_mm: 12.5 },
    });
    expect(interfaceCall({ ...fields, size: 'M3', holes: [{ id: 'a', x: '0', y: '' }] })).toBeNull();
  });

  it('says what the user took away, since the core keeps what a call leaves out', () => {
    const fields = { ...interfaceFields(SCREWS, 'floor'), at: ['0', '0'], turn: '0', holes: [], outline: 'circle' as const, round: '20' };
    expect(interfaceEdit(interfaceCall(fields), SCREWS)).toEqual({
      name: 'deck_mount',
      on: { skeleton: 'deck' },
      outline: { d_mm: 20 },
      at_mm: [0, 0],
      turn_deg: 0,
      holes: [],
    });
    expect(interfaceEdit(interfaceCall({ ...interfaceFields(SCREWS, 'floor'), outline: 'none' }), SCREWS)).toMatchObject({ outline: {} });
  });

  it('gives the next hole a free name', () => {
    const hole = (id: string) => ({ id, x: '0', y: '0' });
    expect(freeHole([])).toBe('a');
    expect(freeHole([hole('a'), hole('c')])).toBe('b');
    const letters = [...'abcdefghijklmnopqrstuvwxyz'].map(hole);
    expect(freeHole(letters)).toBe('h1');
    expect(freeHole([...letters, hole('h1')])).toBe('h2');
  });

  it('says in a word what the parts share', () => {
    expect(interfaceWord(SCREWS)).toBe('2 × M3');
    expect(interfaceWord(PINS)).toBe('1 pin, 4 mm');
    expect(interfaceWord(view({ outline: { d_mm: { expr: 'boss' } } }))).toBe('Outline');
    expect(outlineWord(SCREWS)).toBe('40 mm × 30 mm');
    expect(outlineWord(PINS)).toBe('⌀ 20 mm');
  });
});

describe('two parts that share an interface (F-118, F-119)', () => {
  let core: CoreState;
  const window = new View();
  beforeEach(async () => {
    core = new CoreState(createMockCore());
    await core.start();
    await core.run('project_open', { folder: '/projects/shared' });
  });

  it('shows both sides, the holes and what stands on it in the inspector', () => {
    window.openLayout({ kind: 'interface', name: 'motor_mount' });
    const shown = inspected(core, window)!;
    expect(shown).toMatchObject({ key: 'interface motor_mount', subtitle: 'Interface on deck', inputs: { edit: 'layout.interface.motor_mount' } });
    expect(shown.inputs!.lines).toContainEqual(['Joined by', '4 × M3, Heat-set insert']);
    expect(shown.result.lines).toContainEqual(['Hole a', '-75.00, 10.00, 26.00 mm']);
    expect(shown.table!.rows).toEqual([
      ['Chassis', 'Mount holes', 'screws pass'],
      ['Mount', 'Mount holes', 'holds the screws'],
      ['Mount', '–', 'stands on it'],
    ]);
    // The place says what the part stands on, by the interface's own name.
    window.openLayout({ kind: 'place', place: 'mount', part: 'mount', face: null });
    expect(inspected(core, window)!.subtitle).toBe('Part on motor_mount');
  });

  it('marks its holes in the view by name while its form is open', () => {
    const names = () => skeletonMarks(core, window).map(({ label }) => label);
    window.openLayout({ kind: 'interface', name: 'motor_mount' });
    expect(names()).toEqual(['deck', 'middle', 'a', 'b', 'c', 'd']);
    expect(skeletonMarks(core, window).at(-1)).toEqual({ frame: { kind: 'point', point: [-75, -10, 26] }, label: 'd', accent: true });
    window.openLayout({ kind: 'element', name: 'deck' });
    expect(names()).toEqual(['deck', 'middle']);
  });

  it('answers an edit of one hole with both parts, in one step', async () => {
    const [shared] = core.interfaces;
    const fields = interfaceFields(shared!, '');
    fields.holes[0]!.x = '-18';
    const result = await core.edit('set_interface', interfaceEdit(interfaceCall(fields), shared!)!, 'Move a hole');
    expect(result).toMatchObject({ ok: true, affected: ['chassis', 'mount'], rebuilt: ['chassis', 'mount'], moves: [] });
    expect(core.interfaces[0]!.holes[0]).toEqual({ id: 'a', at_mm: [-78, 10, 26] });
    await core.undo();
    expect(core.interfaces[0]!.holes[0]).toEqual({ id: 'a', at_mm: [-75, 10, 26] });
  });

  it('follows the wheelbase: the plate gets other holes and the mount moves', async () => {
    const result = await core.edit('set_parameter', { name: 'wheelbase', value: '450 mm' }, 'Longer');
    expect(result).toMatchObject({ ok: true, affected: ['chassis'], moves: [{ place: 'mount', part: 'mount' }] });
  });
});
