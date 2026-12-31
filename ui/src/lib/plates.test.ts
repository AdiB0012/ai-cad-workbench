import { afterEach, describe, expect, it } from 'vitest';
import { Actions } from './actions';
import type { BuildPlateView, PieceView, SlicedPart } from './core';
import { CoreState } from './core-state.svelte';
import { createMockCore } from './core/mock';
import { setLocale } from './i18n/index.svelte';
import { hasFailed, movePiece, noteCameOut, registerPlateActions, registerPlateRows, showPlate, whyNotArrange } from './plate-actions';
import { allOnPlates, freePlate, leftOver, openPieces, partsOn, pickedPiece, pickedPlate, pieceCount, pieceName, piecesOf, plateBareNote, platesBeside, plateNotes, plateSupportNote, slicerMoveNote, supportNote, wayOnPlate } from './plates';
import { groupsBesidePlates, piecesNote, plateRowStatus, plateShown } from './print-prep';
import { View } from './view.svelte';

/** A window on the mocked racer, whose wheel stands at four places, with the plates' actions. */
async function open(project = 'racer') {
  const core = createMockCore();
  const state = new CoreState(core);
  await state.start();
  await state.run('project_open', { folder: `/projects/${project}` });
  const actions = new Actions();
  const view = new View();
  view.mode = 'print';
  registerPlateActions(actions, state, view);
  let remove = () => {};
  const rows = () => {
    remove();
    remove = registerPlateRows(actions, state, view);
  };
  const lying = () => state.buildPlates.plates.map(({ number, pieces }) => [number, pieces.map((p) => `${p.part} ${p.copy}`).join(', ')]);
  /** Runs an action as a click does, and waits until the core has answered. */
  const click = async (id: string) => {
    const before = state.project?.revision;
    rows();
    actions.run(id);
    await expect.poll(() => state.project?.revision !== before || view.plateAnswer !== null).toBe(true);
    await new Promise((done) => setTimeout(done));
  };
  return { core, state, actions, view, rows, lying, click };
}

const piece = (part: string, copy: number, more: Partial<PieceView> = {}): PieceView =>
  ({ part, copy, at_mm: [50, 50], size_mm: [10, 10], turn_deg: 0, pose: {}, supports: false, in_the_way: [], ...more }) as PieceView;

afterEach(() => setLocale('en'));

describe('build plates with several parts (F-511)', () => {
  it('lays out what is ready, and opens the first plate', async () => {
    const { state, view, lying, click } = await open();
    expect(whyNotArrange(state)).toBeNull();
    await click('prep.plate');
    expect(lying()).toEqual([
      [1, 'nose 1, rear_wing 1, wheel 1, wheel 2, wheel 3'],
      [2, 'wheel 4'],
    ]);
    expect(plateShown(state, view)?.number).toBe(1);
    expect(partsOn(state.buildPlates.plates[0]!)).toEqual([
      { part: 'nose', count: 1 },
      { part: 'rear_wing', count: 1 },
      { part: 'wheel', count: 3 },
    ]);
    // Their list has them now, so only the part with a failure stays in the others.
    expect(allOnPlates(state, 'wheel')).toBe(true);
    expect(groupsBesidePlates(state).map((g) => [g.need, g.parts.map((p) => p.id)])).toEqual([['check', ['chassis']]]);
  });

  it('names a piece by its number only where there is more than one', async () => {
    const { state } = await open();
    expect(pieceName({ part: 'wheel', copy: 2 }, state)).toBe('Wheel #2');
    expect(pieceName({ part: 'nose', copy: 1 }, state)).toBe('Nose');
    expect([pieceCount(1), pieceCount(5)]).toEqual(['1 piece', '5 pieces']);
    setLocale('de');
    expect([pieceCount(1), pieceCount(5)]).toEqual(['1 Stück', '5 Stück']);
  });

  it('counts what is still to print of a part, and says how much is done', async () => {
    const { state, click } = await open();
    expect(openPieces({ part: 'wheel', needed: 4, printed: 1, on_plates: 2 })).toBe(1);
    expect(openPieces({ part: 'wheel', needed: 1, printed: 1, on_plates: 1 })).toBe(0);
    await click('prep.plate');
    await state.edit('record_plate', { plate: 1, failed: [{ part: 'wheel', copy: 2 }] }, 'Mark plate 1 as printed');
    await expect.poll(() => piecesOf(state, 'wheel')).toEqual({ part: 'wheel', needed: 4, printed: 2, on_plates: 2 });
    const wheel = state.parts.find((p) => p.id === 'wheel')!;
    expect(piecesNote(state, wheel)).toBe('2 of 4 printed');
    expect(plateRowStatus(state, wheel)).toBe('2 of 4 printed');
  });

  it('moves a piece to another plate and to a new one, and follows it there', async () => {
    const { state, view, lying, click } = await open();
    await click('prep.plate');
    showPlate(state, view, 2);
    await state.selectTarget({ part: { part: 'wheel' } }, false);
    expect(pickedPiece(state, view, pickedPlate(state, view))?.copy).toBe(4);
    await click('piece.new');
    // Plate 2 has nothing left, so the piece makes a plate of its own again.
    expect([view.plate, lying().length]).toEqual([3, 2]);
    expect(view.piece).toEqual({ part: 'wheel', copy: 4 });
    await click('piece.to.1');
    // A full plate says no, and the piece stays.
    expect(view.plateAnswer?.result.error?.why).toEqual({ kind: 'plate_full', plate: 1 });
    expect(view.plate).toBe(3);
    await click('piece.off');
    expect(lying()).toHaveLength(1);
  });

  it('puts a piece where it was dropped, and leaves a locked plate alone', async () => {
    const { state, view, actions, rows, click } = await open();
    await click('prep.plate');
    const wheel = state.buildPlates.plates[1]!.pieces[0]!;
    const moved = await movePiece(state, view, 2, wheel, [70, 190]);
    expect(moved?.measure.placed).toMatchObject({ plate: 2, copy: 4, at_mm: [70, 190] });
    await click('plate.lock.2');
    rows();
    showPlate(state, view, 2);
    await state.selectTarget({ part: { part: 'wheel' } }, false);
    expect(actions.get('piece.off')?.why?.()).toBe('plates.whyLocked');
    const refused = await movePiece(state, view, 2, wheel, [128, 128]);
    expect(refused?.error?.why).toEqual({ kind: 'plate_locked', plate: 2 });
    // The other plates can take nothing from it either.
    expect(platesBeside(state, state.buildPlates.plates[0]!)).toEqual([]);
    expect(freePlate(state)).toBe(3);
  });

  it('puts a part on plates as often as it is still needed, in one step', async () => {
    const { state, view, lying, click } = await open();
    await state.selectTarget({ part: { part: 'wheel' } }, false);
    await click('prep.put');
    expect(lying()).toEqual([[1, 'wheel 1, wheel 2, wheel 3, wheel 4']]);
    expect(plateShown(state, view)?.number).toBe(1);
    await state.undo();
    expect(lying()).toEqual([]);
  });

  it('gives way to a part in view that lies elsewhere, but not to one on the plate', async () => {
    const { state, view, click } = await open();
    await click('prep.plate');
    showPlate(state, view, 2);
    await state.selectTarget({ part: { part: 'nose' } }, false);
    expect(pickedPlate(state, view)).toBeNull();
    // The nose lies on plate 1, so that one shows.
    expect(plateShown(state, view)?.number).toBe(1);
    await state.selectTarget({ part: { part: 'chassis' } }, false);
    expect(plateShown(state, view)).toBeNull();
  });

  it('takes the marks of what failed in the form, each piece once', async () => {
    const { state, view, actions, rows, click } = await open();
    await click('prep.plate');
    rows();
    actions.run('plate.record.1');
    const wheel = { part: 'wheel', copy: 2 };
    noteCameOut(view, wheel, false);
    noteCameOut(view, wheel, false);
    expect(view.platePrint?.failed).toEqual([wheel]);
    expect([hasFailed(view, wheel), hasFailed(view, { part: 'wheel', copy: 1 })]).toEqual([true, false]);
    noteCameOut(view, wheel, true);
    expect(view.platePrint?.failed).toEqual([]);
    await click('plate.record.submit');
    expect(view.platePrint).toBeNull();
    expect(state.buildPlates.plates.map((p) => p.number)).toEqual([2]);
  });

  it('says why nothing can be arranged', async () => {
    const { state, core } = await open('workshop');
    expect(whyNotArrange(state)).toBe('plates.whyNothing');
    const empty = new CoreState(core);
    expect(whyNotArrange(empty)).toBe('prep.whyNoPart');
  });
});

describe('what is wrong on a plate, in words', () => {
  const plate = (pieces: PieceView[], more: Partial<BuildPlateView> = {}) => ({ number: 1, printable: false, pieces, ...more }) as BuildPlateView;

  it('names each pair once, what stops the print first', async () => {
    const { state } = await open();
    const [one, two] = [
      { part: 'wheel', copy: 1 },
      { part: 'wheel', copy: 2 },
    ];
    const notes = plateNotes(
      plate([
        piece('nose', 1, { in_the_way: [{ what: 'too_near', piece: one }] }),
        piece('wheel', 1, { in_the_way: [{ what: 'too_near', piece: { part: 'nose', copy: 1 } }, { what: 'piece', piece: two }] }),
        piece('wheel', 2, { in_the_way: [{ what: 'plate', piece: null }, { what: 'piece', piece: one }] }),
      ]),
      state,
    );
    expect(notes).toEqual([
      { text: 'Wheel #1 and Wheel #2 overlap.', stops: true },
      { text: 'Wheel #2 reaches past the usable area of the plate.', stops: true },
      { text: 'Nose and Wheel #1 lie closer to each other than the slicer puts them.', stops: false },
    ]);
  });

  it('names a part without a shape once, and waits while a part rebuilds', async () => {
    const { state } = await open();
    const gone = [piece('wheel', 1, { pose: null }), piece('wheel', 2, { pose: null })];
    expect(plateNotes(plate(gone), state).map((n) => n.text)).toEqual(['Wheel has nothing to print yet, or does not rebuild.']);
    expect(plateNotes(plate(gone, { printable: null }), state)).toEqual([]);
  });

  it('names the parts that need supports, unless that is all of them', async () => {
    await open();
    const mount = piece('motor_mount', 1, { supports: true });
    const note = (...pieces: PieceView[]) => plateSupportNote(plate(pieces, { supports: pieces.some((p) => p.supports) }));
    const some = note(mount, piece('motor_mount', 2, { supports: true }), piece('wheel', 1), piece('nose', 1));
    expect(some?.text).toBe('Turn supports on in the slicer, but only for Motor mount (×2).');
    // The slicer lists each copy of a part by itself.
    expect(some?.how).toContain('each copy of a part');
    expect(note(mount, piece('wheel', 1))?.text).toBe('Turn supports on in the slicer, but only for Motor mount.');
    expect(note(mount)).toEqual({ text: 'Turn supports on in the slicer.', how: null });
    expect(note(piece('wheel', 1))).toBeNull();
    // Not known yet, while a check of a part waits.
    expect(plateSupportNote(plate([mount, piece('wheel', 1, { supports: null })], { supports: null }))).toBeNull();
    setLocale('de');
    expect(note(mount, piece('wheel', 1))?.text).toMatch(/^Stützen im Slicer einschalten, aber nur für .+\.$/);
  });

  it('says where the slicer moves a plate, and what then lies in its way (F-509)', async () => {
    const { state } = await open();
    const wheels = [piece('wheel', 1), piece('wheel', 2)];
    const note = (in_slicer: BuildPlateView['in_slicer'], printable: boolean | null = true) => slicerMoveNote(plate(wheels, { in_slicer, printable }), state);
    expect(note(null)).toBeNull();
    expect(note({ move_mm: [-2.94, 48.3], in_the_way: [] })).toEqual({
      text: 'When the slicer opens this plate, it moves everything on it to the middle, as one: 2.9 mm to the left and 48.3 mm to the back.',
      blocks: false,
    });
    const blocked = note({ move_mm: [0, -11], in_the_way: [{ part: 'wheel', copy: 2 }] });
    expect(blocked?.blocks).toBe(true);
    expect(blocked?.text).toContain('to the middle, as one: 11 mm to the front. There this would lie where the printer cannot print: Wheel #2. Move a piece,');
    // One alone goes to the middle wherever it lies here, so it is moved back there.
    const alone = plate([wheels[0]!], { in_slicer: { move_mm: [-6, 0], in_the_way: [{ part: 'wheel', copy: 1 }] }, printable: true });
    expect(slicerMoveNote(alone, state)).toEqual({
      text: 'The slicer moves it to the middle of the plate, where the printer cannot print all of it. Before you slice, move it 6 mm to the right there.',
      blocks: true,
    });
    // It gives no file while it cannot print as it lies here.
    expect(note({ move_mm: [0, -11], in_the_way: [] }, false)).toBeNull();
    // A side it does not move along is left out.
    expect([wayOnPlate([12, 0]), wayOnPlate([0.04, -11])]).toEqual(['12 mm to the right', '11 mm to the front']);
    setLocale('de');
    expect(wayOnPlate([-2.94, 48.3])).toBe('2,9 mm nach links und 48,3 mm nach hinten');
  });

  it('names the parts that need supports and got none from the slicer (F-510)', async () => {
    const { state } = await open();
    const profile = { slicer: 'orcaslicer' as const, printer: 'P1S', process: 'Standard', filament: 'PLA', layer_height_mm: 0.2, adjusted: false, support_angle_deg: 44 };
    const print = (support_grams: number): SlicedPart => ({ time_s: 60, grams: 5, support_grams, support_cm3: support_grams, profile, cost: null });
    const alone = (part: string, support_grams: number) => ({ part, supports: true, sliced: print(support_grams), not_sliced: null });
    const needy = plate([piece('wheel', 1, { supports: true }), piece('wheel', 2, { supports: true }), piece('nose', 1, { supports: true }), piece('rear_wing', 1)]);
    const note = (sliced: SlicedPart | null) => plateBareNote(state, needy, sliced);
    state.slicing = { ...state.slicing, parts: [alone('wheel', 0), alone('nose', 1.2)] };
    expect(note(print(0))).toBe('The slicer put no supports under Wheel and Nose. What hangs over there prints in the air and can sag.');
    // The plate has some, so the part's own print says which one has none.
    expect(note(print(1.2))).toContain('no supports under Wheel.');
    state.slicing = { ...state.slicing, parts: [alone('wheel', 0.8), alone('nose', 1.2)] };
    expect(note(print(2))).toBeNull();
    expect(note(null)).toBeNull();
    expect(plateBareNote(state, plate([piece('rear_wing', 1)]), print(0))).toBeNull();
  });

  it('names the blocks of a test piece that need supports (F-513)', () => {
    const blocks = [
      { name: 'Stub of Hook', supports: true },
      { name: 'Hinge of Mount', supports: false },
    ];
    expect(supportNote(blocks)?.text).toBe('Turn supports on in the slicer, but only for Stub of Hook.');
    expect(supportNote(blocks.slice(0, 1))?.text).toBe('Turn supports on in the slicer.');
    expect(supportNote(blocks.slice(1))).toBeNull();
    expect(supportNote([])).toBeNull();
  });

  it('names the parts that found no plate', () => {
    expect(leftOver({ plates: [], left: [] })).toBeNull();
    expect(leftOver({})).toBeNull();
    expect(leftOver({ left: [{ part: 'floor_front', count: 1 }, { part: 'floor_rear', count: 1 }] })).toBe(
      'No room on any plate as it lies: Floor front and Floor rear. Lay it another way in Checks, or split it.',
    );
  });
});
