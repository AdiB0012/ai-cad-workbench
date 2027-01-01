import { afterEach, describe, expect, it } from 'vitest';
import { Actions } from './actions';
import { createMockCore } from './core/mock';
import { CoreState } from './core-state.svelte';
import { setLocale } from './i18n/index.svelte';
import { buyEntries, canBuy, registerNotPrinted } from './not-printed';
import { pageParts } from './plan-page';
import { printGroups } from './print-prep';
import { instead, isMade, notMadeTitle } from './references';
import { groupsOf } from './shopping';

async function gearbox() {
  const core = new CoreState(createMockCore());
  await core.start();
  await core.run('project_open', { folder: '/projects/gearbox' });
  const actions = new Actions();
  let remove = registerNotPrinted(actions, core);
  return {
    core,
    actions,
    part: (id: string) => core.parts.find((part) => part.id === id)!,
    /** Runs the switch of a part, as a click on it does. */
    async click(id: string) {
      const [change] = core.history.undo;
      actions.run(`part.buy.${id}`);
      await expect.poll(() => core.history.undo[0] !== change && core.pending === 0).toBe(true);
      // The window does this whenever the parts change.
      remove();
      remove = registerNotPrinted(actions, core);
    },
  };
}

afterEach(() => setLocale('en'));

describe('a part the user drew and buys (F-404)', () => {
  it('leaves the checks, the plates, the prints and the plan page for the shopping list, and comes back', async () => {
    const { core, part, click } = await gearbox();
    const { id } = core.parts[0]!;
    const lists = () => ({
      checked: core.checks.find((one) => one.part === id)?.results.length !== 0,
      printed: core.shopping.printed.some((one) => one.part === id),
      plates: core.buildPlates.parts.some((one) => one.part === id),
      prep: printGroups(core.parts).some(({ parts }) => parts.some((one) => one.id === id)),
      page: pageParts(core.plan, core.parts).some((one) => one.id === id),
      weighed: core.analysis.parts.some((one) => one.part === id),
    });
    const all = { checked: true, printed: true, plates: true, prep: true, page: true, weighed: true };
    expect(lists()).toEqual(all);
    await click(id);
    expect([isMade(part(id)), instead(part(id)), notMadeTitle(part(id)), canBuy(part(id))]).toEqual([false, 'reference.bought', 'reference.notPrintedTitle', true]);
    // One that does not rebuild says that in place of it, in the tree and in the plan.
    expect(instead({ ...part(id), lifecycle: { ...part(id).lifecycle, failed: true } })).toBeNull();
    expect(lists()).toEqual({ checked: false, printed: false, plates: false, prep: false, page: false, weighed: false });
    expect(core.checks.find((one) => one.part === id)?.error?.code).toBe('bought');
    const components = groupsOf(core.shopping).find((group) => group.rows.some(({ item }) => item.part?.id === id));
    expect(components?.rows.find(({ item }) => item.part?.id === id)).toMatchObject({ key: `part.${id}`, count: 1, item: { kind: 'part', part: { id, name: part(id).name } } });
    await click(id);
    expect(lists()).toEqual(all);
  });

  it('is named in the switch and in the history, in both languages', async () => {
    const { core, actions, part, click } = await gearbox();
    const { id } = core.parts[0]!;
    const of = () => actions.get(`part.buy.${id}`);
    expect([of().label(), of().title?.(), of().pressed?.()]).toEqual(['part.buy', 'part.buyTitle', false]);
    await click(id);
    expect([of().title?.(), of().pressed?.()]).toEqual(['part.printTitle', true]);
    expect(core.history.undo[0]).toBe(`${part(id).name} is bought, not printed`);
    setLocale('de');
    await click(id);
    expect(core.history.undo[0]).toBe(`${part(id).name} wird wieder gedruckt`);
  });

  it('is offered for one whole part, and not for a file, a component or a piece', async () => {
    const { core, actions, part } = await gearbox();
    const { id } = core.parts[0]!;
    expect(buyEntries(actions, core)).toEqual([]);
    await core.selectTarget({ part: { part: id } }, false);
    expect(buyEntries(actions, core)).toEqual([`part.buy.${id}`]);
    const one = part(id);
    expect(canBuy(one)).toBe(true);
    expect(canBuy({ ...one, bought: true })).toBe(false);
    expect(canBuy({ ...one, printed_as: ['a', 'b'] })).toBe(false);
    expect(canBuy({ ...one, piece: { of: 'whole', number: 1 } as never })).toBe(false);
    // A loose pin has no number: a steel one can be bought.
    expect(canBuy({ ...one, piece: { of: 'whole' } as never })).toBe(true);
  });
});
