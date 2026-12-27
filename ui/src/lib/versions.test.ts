// What the window says of the kept versions and the variants, and what their
// buttons do (F-114, F-209, F-205).
import { afterEach, describe, expect, it } from 'vitest';
import { Actions } from './actions';
import { brokenParts, comparedRows } from './compared';
import { CoreState } from './core-state.svelte';
import { createMockCore } from './core/mock';
import type { PartChecks, VersionView } from './core';
import { setLocale } from './i18n/index.svelte';
import { EditMenu } from './menu/edit-menu.svelte';
import { registerVersionRows } from './version-actions';
import { openVariant, variantName, variantTaken, versionName } from './versions';
import { View } from './view.svelte';

async function open(project: string) {
  const core = createMockCore();
  const state = new CoreState(core);
  await state.start();
  await state.run('project_open', { folder: `/projects/${project}` });
  return { core, state, set: (name: string, value: string) => state.edit('set_parameter', { name, value }, `Set ${name}`) };
}

const KEPT: VersionView = { id: '2026-12-22T10-00-00Z', at: '2026-12-22T10:00:00Z', name: null, reason: 'kept', variant: null, printed: [], same: false, held: null, error: null };

/** What a comparison reads of the state, to be changed for a test. */
const plain = ({ versions, slicing, project, parts }: CoreState) => ({ versions, slicing, project, parts });

afterEach(() => setLocale('en'));

describe('the words of the versions', () => {
  it('names a version by its name, or by why the app kept it', () => {
    expect(versionName({ ...KEPT, name: 'Thin base', reason: 'printed', printed: ['Nose'] })).toBe('Thin base');
    expect(versionName({ ...KEPT, reason: 'printed', printed: ['Nose', 'Wing'] })).toBe('Printed: Nose, Wing');
    // The print was taken out of the project since.
    expect(versionName({ ...KEPT, reason: 'printed' })).toBe('Printed');
    expect(versionName({ ...KEPT, reason: 'left' })).toBe('Before a change of variant');
    expect(versionName({ ...KEPT, reason: 'replaced' })).toBe('Before going back to a version');
    expect(versionName({ ...KEPT, at: null, reason: null, error: 'not JSON' })).toBe('Version that cannot be read');
  });

  it('lets no variant take a name that is there, in whatever case, nor that of the original', async () => {
    const { state } = await open('workshop');
    await state.edit('start_variant', { name: 'Long nose' }, 'Start');
    const { id } = openVariant(state)!;
    expect(state.versions.variants.map(variantName)).toEqual(['Original', 'Long nose']);
    expect(variantTaken(state, null, ' long  NOSE ')).toBe(true);
    // It may keep its own name in another case.
    expect(variantTaken(state, id, 'Long Nose')).toBe(false);
    expect(variantTaken(state, id, 'original')).toBe(true);
    expect(variantTaken(state, null, 'Short nose')).toBe(false);
  });
});

describe('a comparison', () => {
  it('lists what differs in the parts, the checks and the whole project', async () => {
    const { state, set } = await open('workshop');
    expect(comparedRows(state)).toEqual([]);
    await state.run('version_keep', { name: 'Thin base' });
    await set('base_t', '6 mm');
    await state.edit('set_export_resolution', { resolution: 'coarse' }, 'Coarse');
    const [version] = state.versions.versions;
    expect(await state.run('version_compare', { id: version!.id })).toBe(true);
    expect(state.previewed).toBe('version');
    expect(state.compared?.name).toBe('Thin base');
    const rows = comparedRows(state);
    expect(rows).toContainEqual(expect.objectContaining({ label: 'base_t', before: '6.00 mm', after: '4.00 mm' }));
    expect(rows).toContainEqual({ label: 'Export resolution', before: null, after: null, note: 'different' });
    expect(brokenParts(state)).toEqual([]);

    await state.run('version_back');
    expect(state.previewed).toBeNull();
    expect(comparedRows(state)).toEqual([]);
  });

  it('leaves out a check that only one side ran and that passes', async () => {
    const { state } = await open('no-target');
    await state.run('version_keep', { name: 'For no printer' });
    await state.edit('set_parameter', { name: 'base_t', value: '6 mm' }, 'Set base_t');
    await state.run('version_compare', { id: state.versions.versions[0]!.id });
    const part = 'motor_mount';
    const of = (results: PartChecks['results']): PartChecks[] => [{ part, state: results.length > 0 ? 'checked' : 'unchecked', results, not_checked: [] } as unknown as PartChecks];
    const ran = of([
      { check: 'bridge', status: 'pass' },
      { check: 'island', status: 'fail' },
    ] as unknown as PartChecks['results']);
    // As when one of the two is made for no printer yet, in either direction.
    for (const [here, there] of [
      [of([]), ran],
      [ran, of([])],
    ] as const) {
      const checked = (row: { label: string }) => row.label.startsWith('Motor mount · ');
      const core = { ...plain(state), checks: here, pendingChange: { ...state.pendingChange!, checks: there } } as unknown as CoreState;
      expect(comparedRows(core).filter(checked)).toHaveLength(1);
    }
  });

  it('gives its place to the comparison with another version', async () => {
    const { state, set } = await open('workshop');
    await state.run('version_keep', { name: 'Thin base' });
    await set('base_t', '5 mm');
    await state.run('version_keep', { name: 'Middle base' });
    await set('base_t', '6 mm');
    for (const name of ['Thin base', 'Middle base']) {
      await state.run('version_compare', { id: state.versions.versions.find((v) => v.name === name)!.id });
      expect(state.compared?.name).toBe(name);
    }
    expect(comparedRows(state)[0]).toMatchObject({ before: '6.00 mm', after: '5.00 mm' });
  });
});

describe('the buttons of a version', () => {
  // A button holds the action it was drawn with, so that one has to go on speaking of the version as it is now.
  it('go by what the version is now', async () => {
    const { state, set } = await open('workshop');
    await state.run('version_keep', { name: 'Thin base' });
    const { id } = state.versions.versions[0]!;
    const actions = new Actions();
    registerVersionRows(actions, state, new View(), new EditMenu());
    const drawn = actions.get(`version.compare.${id}`);
    expect(drawn.enabled?.()).toBe(false);
    expect(drawn.why?.()).toBe('versions.whySame');
    await set('base_t', '6 mm');
    expect(drawn.enabled?.()).toBe(true);
    await state.run('version_rename', { id, name: 'Slim base' });
    expect(drawn.params?.()).toMatchObject({ name: 'Slim base' });
  });

  it('do not delete a version that a variant is in, and say why', async () => {
    const { state } = await open('workshop');
    await state.edit('start_variant', { name: 'Long nose' }, 'Start');
    const { id } = state.versions.versions[0]!;
    const actions = new Actions();
    registerVersionRows(actions, state, new View(), new EditMenu());
    const drop = actions.get(`version.delete.${id}`);
    expect(drop.why?.()).toBe('versions.whyHeld.variant');
    expect(await state.run('version_delete', { id })).toBe(false);
    expect(state.failure?.code).toBe('version_held');
    // Back in the original, undo still leads to the variant: its version stays.
    await state.edit('open_variant', {}, 'Original');
    await state.edit('change_variant', { variant: 'long_nose', remove: true }, 'Remove');
    expect(state.versions.variants).toEqual([]);
    expect(drop.why?.()).toBe('versions.whyHeld.undo');
  });
});
