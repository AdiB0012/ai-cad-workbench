import { beforeEach, describe, expect, it } from 'vitest';
import { Actions } from './actions';
import { createMockCore } from './core/mock';
import { TREE_SECTIONS } from './core/types';
import { CoreState } from './core-state.svelte';
import { openedPart, openPart, registerBoughtActions, registerTreeActions, selectBought } from './project-tree';
import { View } from './view.svelte';

async function start(folder: string) {
  const mock = createMockCore();
  const state = new CoreState(mock);
  await state.start();
  await state.run('project_open', { folder });
  return { mock, state, view: new View() };
}

/** What the core holds as selected. */
const picked = (state: CoreState) => state.selectedRefs.map((s) => `${s.part} ${JSON.stringify(s.reference)}`);

describe('the open part', () => {
  it('is the one last in view, else the first', async () => {
    const { state, view } = await start('/projects/hinges');
    expect(openedPart(state, view)?.id).toBe('mount');
    view.lastPart = 'lid';
    expect(openedPart(state, view)?.id).toBe('lid');
    view.lastPart = 'gone';
    expect(openedPart(state, view)?.id).toBe('mount');
  });

  it('opens without what is selected on another part', async () => {
    const { state, view } = await start('/projects/hinges');
    await state.selectTarget({ part: { part: 'mount' } }, false);
    openPart(state, view, 'mount');
    expect(state.selectedRefs).toHaveLength(1);
    openPart(state, view, 'lid');
    expect(openedPart(state, view)?.id).toBe('lid');
    await expect.poll(() => state.selectedRefs).toEqual([]);
  });
});

describe('selectBought', () => {
  let car: Awaited<ReturnType<typeof start>>;
  beforeEach(async () => (car = await start('/projects/full-car')));
  const bought = (kind: string) => car.state.bought.find((b) => b.item.kind === kind)!;

  it('selects all that places it, the open part last so that it stays open', async () => {
    const { state, view } = car;
    view.lastPart = 'chassis_middle';
    view.hidden.add('chassis_rear');
    await selectBought(state, view, bought('heat_insert'));
    const inserts = (part: string) => `${part} {"feature":"inserts"}`;
    expect(picked(state)).toEqual(['chassis_front', 'chassis_rear', 'chassis_middle'].map(inserts));
    expect(state.partInView?.id).toBe('chassis_middle');
    expect(state.selected).toEqual({ part: 'chassis_middle', feature: 'inserts' });
    expect(view.hidden.has('chassis_rear')).toBe(false);
  });

  it('opens the first part that holds one when the open part has none', async () => {
    const { state, view } = car;
    view.lastPart = 'halo';
    await selectBought(state, view, bought('bearing'));
    expect(state.partInView?.id).toBe('upright_front_left');
    expect(picked(state)).toHaveLength(4);
  });

  it('picks nothing in a part the core left out, such as one that does not rebuild', async () => {
    const { state, view } = car;
    view.lastPart = 'chassis_middle';
    const select = state.selectTarget.bind(state);
    state.selectTarget = () => select({ features: [{ part: 'chassis_front', feature: 'inserts' }] }, false);
    await selectBought(state, view, bought('heat_insert'));
    expect(state.partInView?.id).toBe('chassis_front');
    expect(state.selected).toBeNull();
  });

  it('is an action, pressed while just that is selected', async () => {
    const { state, view } = car;
    const actions = new Actions();
    registerBoughtActions(actions, state, view);
    const [bearing, screw] = ['bought.bearing.608', 'bought.screw.M3.10'].map((id) => actions.get(id));
    actions.run('bought.bearing.608');
    await expect.poll(() => bearing!.pressed?.()).toBe(true);
    expect(screw!.pressed?.()).toBe(false);
    await state.selectTarget({ part: { part: 'halo' } }, true);
    expect(bearing!.pressed?.()).toBe(false);
  });
});

describe('a picked feature', () => {
  it('is let go once only another part is selected', async () => {
    const { state } = await start('/projects/hinges');
    const feature = state.parts[0]!.features[0]!.id;
    state.select('mount', feature);
    await state.selectTarget({ part: { part: 'mount' } }, false);
    expect(state.selected).toEqual({ part: 'mount', feature });
    // With both selected it stays, and without a selection.
    await state.selectTarget({ part: { part: 'lid' } }, true);
    expect(state.selected).toEqual({ part: 'mount', feature });
    await state.clearSelection();
    expect(state.selected).toEqual({ part: 'mount', feature });
    await state.selectTarget({ part: { part: 'lid' } }, false);
    expect(state.selected).toBeNull();
  });
});

describe('the sections', () => {
  it('fold by actions, and open what is out of sight', async () => {
    // The one with imported files has every section but that of a layout.
    const { state, view } = await start('/projects/traced');
    const actions = new Actions();
    registerTreeActions(actions, state, view);
    for (const section of TREE_SECTIONS.filter((one) => one !== 'layout')) {
      actions.run(`tree.section.${section}`);
      expect(view.closed.has(section)).toBe(true);
      actions.run(`tree.section.${section}`);
      expect(view.closed.has(section)).toBe(false);
    }
    // With the panel closed it comes into view instead of folding.
    view.panels.project = 'hidden';
    actions.run('tree.section.features');
    expect(view.panels.project).toBe('open');
    expect(view.closed.size).toBe(0);
  });

  it('leave out the imported files where there are none, and the layout in a project that started empty', async () => {
    const { state, view } = await start('/projects/hinges');
    const actions = new Actions();
    registerTreeActions(actions, state, view);
    expect(actions.isEnabled('tree.section.imports')).toBe(false);
    expect(actions.isEnabled('tree.section.layout')).toBe(false);
    expect(actions.isEnabled('tree.section.parts')).toBe(true);
  });

  it('have the layout where the project started from one (F-413)', async () => {
    const core = createMockCore();
    const state = new CoreState(core);
    const view = new View();
    await state.start();
    core.pickFolder('/projects/my-car');
    await state.pickAndCreate('Choose', { input: { layout: 'f1_pan_car', language: 'en' }, label: 'Start' });
    const actions = new Actions();
    registerTreeActions(actions, state, view);
    expect(actions.isEnabled('tree.section.layout')).toBe(true);
  });

  it('open for what is shown in them', () => {
    const view = new View();
    for (const section of TREE_SECTIONS) view.fold(section, true);
    view.show({ part: 'mount', feature: 'plate' });
    expect(view.closed.has('features')).toBe(false);
    view.show({ parameter: 'wall' });
    expect(view.closed.has('parameters')).toBe(false);
    view.show({ part: 'mount', print: 1 });
    expect([...view.closed]).toEqual(['layout', 'parts', 'components', 'imports', 'decisions']);
  });
});
