import { beforeEach, describe, expect, it } from 'vitest';
import byHand from '../../../tests/mirrored-by-hand.json';
import { createMockCore } from '../core/mock';
import type { FeatureView, PartMesh, PartView, PlaceView } from '../core/types';
import { CoreState } from '../core-state.svelte';
import { learnNames } from '../names.svelte';
import { canMirror, imagesOf, mirrorCall, onOriginal, otherSide, planesOf, startMirror, textsOf, type MirrorValues, type Pair } from './mirror';

const text = (says: string, more: Partial<FeatureView> = {}) => ({ id: 'label', name: 'Label', kind: 'text', suppressed: false, inputs: { text: says }, ...more }) as unknown as FeatureView;
const part = (id: string, name: string, features: FeatureView[], follows?: string) => ({ id, name, features, prints: [], ...(follows && { follows }) }) as unknown as PartView;
const mirrored = (place: string, of: string, mirrored: string, across: string) => ({ place, part: of, input: { part: of }, mirrors: { mirrored, across, plane: 'XZ' } }) as unknown as PlaceView;

const LEFT = part('side_pod_left', 'Side pod left', [text('L')]);
const RIGHT = part('side_pod_right', 'Side pod right', [text('R')], 'side_pod_left');
const alone = { parts: [LEFT], places: [], skeleton: [] };
const both = { parts: [LEFT, RIGHT], places: [mirrored('side_pod_right', 'side_pod_right', 'side_pod_left', 'centre')], skeleton: [] };

const values = (typed: Partial<MirrorValues>, pair: Pair, model: typeof alone | typeof both) =>
  startMirror(typed, pair, model, (name) => `${name} mirrored`, pair.image ? '' : `The mirror image of ${pair.of.name}`);
const callFor = (typed: Partial<MirrorValues>, pair: Pair = { of: LEFT, image: null }, model: typeof alone | typeof both = alone) => mirrorCall(values(typed, pair, model), pair, model);

describe('the form of a mirrored part (F-101)', () => {
  it('makes the call the core takes', () => {
    // crates/acw-app/tests/mirrored_parts.rs runs the same call on the real kernel.
    expect(callFor({})).toEqual(byHand.make);
  });

  it('knows the other side by its name, in both languages', () => {
    const pairs = { 'Side pod left': 'Side pod right', 'LEFT arm': 'RIGHT arm', wheel_fl: 'wheel_fr', L: 'R', 'Linker Arm': 'Rechter Arm', 'Halter links': 'Halter rechts', 'Linkes Blech': 'Rechtes Blech' };
    for (const [one, other] of Object.entries(pairs)) expect([otherSide(one), otherSide(other)]).toEqual([other, one]);
    // A side is a word of its own.
    for (const none of ['Cleft', 'Bright cover', 'Plate']) expect(otherSide(none)).toBeNull();
    expect(values({}, { of: part('bracket', 'Bracket', []), image: null }, alone).name).toBe('Bracket mirrored');
    expect(values({}, { of: LEFT, image: null }, both).name).not.toBe('Side pod right');
  });

  it('leaves a text alone that says no side, and waits for what every text says', () => {
    const plain = { of: part('side_pod_left', 'Side pod left', [text('ACW 7')]), image: null };
    expect(callFor({}, plain)?.input).toMatchObject({ texts: [{ id: 'label', text: 'ACW 7' }] });
    expect(callFor({ texts: { label: ' ' } })).toBeNull();
    // One that is switched off says nothing, and a part without texts sends none.
    const off = { of: part('side_pod_left', 'Side pod left', [text('L', { suppressed: true })]), image: null };
    expect(callFor({}, off)?.input).not.toHaveProperty('texts');
  });

  it('waits for a name nobody has and a plane', () => {
    for (const typed of [{ name: ' ' }, { name: 'Side pod left' }, { across: '' }]) expect(callFor(typed), JSON.stringify(typed)).toBeNull();
    expect(callFor({ intent: ' ' })?.input).not.toHaveProperty('intent');
  });

  it('changes only what the user changed on a part that follows already', () => {
    const pair = { of: LEFT, image: RIGHT };
    expect(values({}, pair, both)).toMatchObject({ name: 'Side pod right', across: 'centre', texts: { label: 'R' } });
    expect(callFor({}, pair, both)).toBeNull();
    const say = (label: string) => ({ texts: { label } });
    expect(callFor(say('R2'), pair, both)?.input).toEqual({ part: 'side_pod_right', of: 'side_pod_left', texts: [{ id: 'label', text: 'R2' }] });
    expect(callFor({ across: 'YZ' }, pair, both)?.input).toEqual({ part: 'side_pod_right', of: 'side_pod_left', across: 'YZ', texts: [{ id: 'label', text: 'R' }] });
  });

  it('offers the planes of the skeleton, then the ones through the origin', () => {
    expect(planesOf({ skeleton: [{ name: 'axle', kind: 'axis' }, { name: 'centre', kind: 'plane' }] as never })).toEqual(['centre', 'XY', 'XZ', 'YZ']);
  });

  it('is for a part with something to mirror that follows no other', () => {
    expect([canMirror(LEFT), canMirror(RIGHT), canMirror(part('empty', 'Empty', []))]).toEqual([true, false, false]);
    // A rod the user buys has another side too, one of a component has not (F-404).
    expect([canMirror({ ...LEFT, not_printed: true }), canMirror({ ...LEFT, bought: true })]).toEqual([true, false]);
    expect(imagesOf(both.parts, 'side_pod_left')).toEqual([RIGHT]);
    expect(textsOf(RIGHT)).toEqual([{ id: 'label', name: 'Label', says: 'R' }]);
  });
});

describe('what is picked on a mirrored part', () => {
  const meshes = [{ part: 'side_pod_left', bodies: [{ handle: 'h1', faces: [['shell.end'], ['shell.side.a', 'shell.side.b']], edges: [[0, 1]] }] }] as unknown as PartMesh[];
  const on = (kind: 'face' | 'edge' | 'feature' | 'part', reference: unknown) => onOriginal({ part: 'side_pod_right', kind, reference } as never, 'side_pod_left', meshes);

  it('is the same thing on the original', () => {
    expect(on('face', { face: 'shell.side.b' })).toEqual({ face: { handle: 'h1', face: 1, part: 'side_pod_left' } });
    expect(on('edge', { edge: ['shell.side.a', 'shell.end'] })).toEqual({ edge: { handle: 'h1', faces: [0, 1], part: 'side_pod_left' } });
    expect(on('feature', { feature: 'shell' })).toEqual({ features: [{ part: 'side_pod_left', feature: 'shell' }] });
    // The whole part where the original shows no such face.
    for (const lost of [on('part', null), on('face', { face: 'gone' }), on('edge', { edge: ['gone', 'shell.end'] })]) expect(lost).toEqual({ part: { part: 'side_pod_left' } });
  });
});

// The mocked core, so that the window's tests see what the real one does.
describe('a mirrored part in the mocked core', () => {
  let state: CoreState;
  beforeEach(async () => {
    state = new CoreState(createMockCore());
    await state.start();
    await state.run('project_open', { folder: '/projects/racer' });
    learnNames(state.parts, null);
  });
  const edit = (tool: string, input: Record<string, unknown>) => state.edit(tool, input, tool, tool === 'delete_part');
  const of = (id: string) => state.parts.find((p) => p.id === id);

  it('follows its original, stands mirrored, and goes away with one undo step', async () => {
    expect(await edit('mirror_part', { part: 'nose_two', of: 'nose' })).toMatchObject({ ok: true, measure: { follows: 'nose', places: ['nose_two'] } });
    expect(of('nose_two')).toMatchObject({ follows: 'nose', name: 'Nose two' });
    expect(of('nose_two')?.features.every(({ settable }) => !settable)).toBe(true);
    expect(state.places.find(({ place }) => place === 'nose_two')).toMatchObject({ mirrors: { mirrored: 'nose', across: 'XZ' }, error: null });
    await edit('set_name', { part: 'nose', id: of('nose')!.features[0]!.id, name: 'Tip' });
    expect(of('nose_two')?.features[0]?.name).toBe('Tip');
    await state.undo();
    await state.undo();
    expect([of('nose_two'), state.places.some(({ place }) => place === 'nose_two')]).toEqual([undefined, false]);
  });

  it('takes no change of its features, and keeps its original', async () => {
    await edit('mirror_part', { part: 'nose_two', of: 'nose' });
    const feature = of('nose')!.features[0]!.id;
    expect((await edit('delete_feature', { part: 'nose_two', feature }))?.error?.why).toEqual({ kind: 'follows', original: 'nose' });
    expect((await edit('delete_part', { part: 'nose' }))?.error?.why).toEqual({ kind: 'has_image', image: 'nose_two' });
    expect((await edit('mirror_part', { part: 'nose_two' }))?.ok).toBe(true);
    expect(of('nose_two')?.follows).toBeUndefined();
    expect((await edit('delete_part', { part: 'nose' }))?.ok).toBe(true);
    expect((await edit('delete_part', { part: 'nose_two' }))?.ok).toBe(true);
  });
});
