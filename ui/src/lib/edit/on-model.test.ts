import { flushSync } from 'svelte';
import { describe, expect, it } from 'vitest';
import type { EditResult, ModelSize, PreviewView } from '../core/types';
import type { CoreState } from '../core-state.svelte';
import type { EditMenu } from '../menu/edit-menu.svelte';
import { OnModel, type Drag } from './on-model.svelte';

const OK = { ok: true, error: null } as unknown as EditResult;
const REFUSED = { ok: false, error: { code: 'INVALID_INPUT', part: 'plate', feature: 'base', message: 'too thick' } } as unknown as EditResult;
const THICKNESS: ModelSize = { feature: 'base', name: 'distance_mm', value: 4, unit: 'mm', faces: ['base.end'], field: 'distance_mm', moves: 1 };
const FACE = { part: 'plate', reference: { face: 'base.end' } };
const ID = 'own:plate:base:distance_mm';

/** A core whose answers a test gives one by one. */
function stage() {
  const asked: { values: unknown[]; answer: (draft: { result: EditResult; preview: PreviewView | null } | null) => void }[] = [];
  const edits: { input: Record<string, unknown>; answer: (result: EditResult | null) => void }[] = [];
  const core = {
    project: { revision: 1 },
    failure: null as { code: string; detail: string } | null,
    parts: [{ id: 'plate', features: [{ id: 'base', inputs: { distance_mm: 4 } }] }],
    parameters: [],
    sizes: [THICKNESS],
    sizesOf: () => Promise.resolve(core.sizes),
    previewAll: (calls: { input: { set: Record<string, unknown> } }[]) =>
      new Promise((answer) => asked.push({ values: calls.map((c) => c.input.set.distance_mm), answer })),
    edit: (_tool: string, input: Record<string, unknown>) => new Promise((answer) => edits.push({ input, answer })),
  };
  const menu = { draft: null as PreviewView | null };
  const onModel = new OnModel(core as unknown as CoreState, menu as unknown as EditMenu);
  const grab = () => onModel.grab({ size: onModel.sizes[0]!, face: { body: 'b', face: 0 }, point: [0, 0, 4], way: [0, 0, 1] } satisfies Drag);
  return { asked, edits, core, menu, onModel, grab };
}

const ghost = (revision: number) => ({ revision }) as unknown as PreviewView;
/** Lets every promise that is due go on. */
const settle = async () => {
  await new Promise((done) => setTimeout(done));
  flushSync();
};

describe('OnModel', () => {
  it('shows the sizes of what is picked, and only the newest answer', async () => {
    const { onModel, core } = stage();
    const answers: ((sizes: ModelSize[]) => void)[] = [];
    core.sizesOf = () => new Promise((answer) => answers.push(answer));
    void onModel.follow(FACE);
    void onModel.follow({ part: 'plate', reference: { feature: 'base' } });
    answers[1]!([THICKNESS]);
    await settle();
    answers[0]!([{ ...THICKNESS, value: 99 }]);
    await settle();
    expect(onModel.sizes.map(({ id, value }) => [id, value])).toEqual([[ID, 4]]);
    await onModel.follow(null);
    expect(onModel.sizes).toEqual([]);
  });

  it('keeps what is typed while the core says the same again, and ends it when the model or the pick changes', async () => {
    const { onModel, core } = stage();
    await onModel.follow(FACE);
    onModel.edit(ID);
    await onModel.follow({ ...FACE });
    expect(onModel.active).toBe(ID);
    core.project = { revision: 2 };
    await onModel.follow({ ...FACE });
    expect(onModel.active).toBeNull();
    onModel.edit(ID);
    await onModel.follow({ part: 'plate', reference: { feature: 'base' } });
    expect(onModel.active).toBeNull();
  });

  it('asks for the newest value of a drag only, one at a time, and keeps one at its end', async () => {
    const { onModel, asked, edits, menu, grab } = stage();
    await onModel.follow(FACE);
    grab();
    for (const by of [0.1, 1, 1.2, 2, 3]) onModel.pull(by);
    expect(onModel.value).toBe(7);
    expect(onModel.pulled).toBe(3);
    await settle();
    // The first value is on its way; of those since, the newest waits.
    expect(asked.map((a) => a.values)).toEqual([[5]]);
    asked[0]!.answer({ result: OK, preview: ghost(1) });
    await settle();
    expect(menu.draft).toEqual(ghost(1));
    expect(asked.map((a) => a.values)).toEqual([[5], [7]]);

    const ended = onModel.release();
    // Nothing moves it any more, also not an answer that comes late.
    onModel.pull(9);
    onModel.leave();
    asked[1]!.answer({ result: OK, preview: ghost(2) });
    await settle();
    expect(onModel.value).toBe(7);
    expect(menu.draft).toEqual(ghost(1));
    expect(edits.map((e) => e.input)).toEqual([{ part: 'plate', id: 'base', set: { distance_mm: 7 } }]);
    edits[0]!.answer(OK);
    await ended;
    expect([onModel.active, menu.draft, onModel.sizes[0]!.value]).toEqual([null, null, 7]);
    expect(asked).toHaveLength(2);
  });

  it('changes nothing when a drag is left, or ends where it began', async () => {
    const { onModel, asked, edits, menu, grab } = stage();
    await onModel.follow(FACE);
    grab();
    onModel.pull(2);
    await settle();
    onModel.leave();
    asked[0]!.answer({ result: OK, preview: ghost(1) });
    await settle();
    expect([onModel.active, menu.draft]).toEqual([null, null]);

    grab();
    onModel.pull(2);
    await settle();
    asked[1]!.answer({ result: OK, preview: ghost(1) });
    await settle();
    onModel.pull(0);
    expect([onModel.value, menu.draft]).toEqual([4, null]);
    await onModel.release();
    expect(onModel.active).toBeNull();
    expect(edits).toEqual([]);
  });

  it('opens the field with the value and the reason when the core refuses the end of a drag', async () => {
    const { onModel, core, asked, edits, grab } = stage();
    await onModel.follow(FACE);
    grab();
    onModel.pull(6);
    await settle();
    asked[0]!.answer({ result: REFUSED, preview: null });
    await settle();
    expect(onModel.refused).toBe(true);
    const ended = onModel.release();
    edits[0]!.answer(REFUSED);
    await ended;
    expect(onModel.drag).toBeNull();
    expect(onModel.open).toEqual({ id: ID, tried: { text: '10', result: REFUSED } });
    expect(core.failure).toBeNull();
  });

  const TOP = { part: 'plate', reference: { feature: 'top' } };
  /** The sizes of `TOP`, once something else than a face of `base` is picked. */
  const topToo = (core: ReturnType<typeof stage>['core']) => {
    core.parts[0]!.features.push({ id: 'top', inputs: { distance_mm: 2 } });
    core.sizes = [{ ...THICKNESS, feature: 'top', value: 2 }];
  };

  it('shows another pick at once while the end of a drag is on its way, and says a refusal in the notice', async () => {
    const { onModel, core, edits, menu, grab } = stage();
    await onModel.follow(FACE);
    grab();
    onModel.pull(6);
    const ended = onModel.release();
    topToo(core);
    await onModel.follow(TOP);
    expect([onModel.active, onModel.sizes.map((size) => size.id)]).toEqual([null, ['own:plate:top:distance_mm']]);
    edits[0]!.answer(REFUSED);
    await ended;
    expect([onModel.active, onModel.open, menu.draft]).toEqual([null, null, null]);
    expect(core.failure?.code).toBe('edit_refused');
    expect(core.failure?.detail).toContain('Plate · Base');
  });

  it('does the same for a typed value, and says nothing when it was kept', async () => {
    const { onModel, core, edits } = stage();
    await onModel.follow(FACE);
    const [size] = onModel.sizes;
    const call = { tool: 'set_feature', input: { set: { distance_mm: 7 } }, label: '' };
    topToo(core);
    for (const [answer, code] of [[OK, undefined], [REFUSED, 'edit_refused']] as const) {
      await onModel.follow(FACE);
      onModel.edit(ID);
      const sent = onModel.send(size!, call, 7);
      await onModel.follow(TOP);
      edits.at(-1)!.answer(answer);
      expect(await sent).toBe(answer);
      expect([onModel.active, onModel.sending, onModel.sizes[0]!.value, core.failure?.code]).toEqual([null, false, 2, code]);
    }
  });
});
