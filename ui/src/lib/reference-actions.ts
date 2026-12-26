// The actions of the files the user brought in (F-700, F-704, F-709), one
// of each for every file and blueprint, so the palette lists them while the
// project panel is closed (NF-20). The window shows them in the project
// panel's section "Imported files".
import type { Actions } from './actions';
import type { CoreState } from './core-state.svelte';
import { t } from './i18n/index.svelte';
import { lockedBy, openTool } from './menu/design-bar';
import type { EditMenu } from './menu/edit-menu.svelte';
import { readable } from './names.svelte';
import { fileName } from './references';
import type { View } from './view.svelte';

export function registerReferenceActions(actions: Actions, core: CoreState, view: View, menu: EditMenu): () => void {
  const why = () => lockedBy(core) ?? (menu.sending ? 'design.sending' : null);
  const enabled = () => why() === null;
  const files = core.imports.files.map(({ file }) =>
    actions.register({
      id: `reference.edit.${file}`,
      label: () => 'reference.edit',
      params: () => ({ file: fileName(core, file) ?? '' }),
      enabled,
      why,
      pressed: () => view.describing === file,
      run: () => {
        view.describing = view.describing === file ? null : file;
        if (view.describing !== null) view.showTree('imports');
      },
    }),
  );
  const blueprints = core.imports.blueprints.flatMap(({ id }) => {
    const params = () => ({ name: readable(id) });
    const hidden = () => view.hiddenSheets.has(id);
    const open = () => menu.bar === 'import' && menu.laying?.id === id;
    return [
      actions.register({
        id: `blueprint.eye.${id}`,
        label: () => (hidden() ? 'blueprint.show' : 'blueprint.hide'),
        params,
        run: () => void (hidden() ? view.hiddenSheets.delete(id) : view.hiddenSheets.add(id)),
      }),
      actions.register({
        id: `blueprint.edit.${id}`,
        label: () => 'blueprint.edit',
        params,
        enabled,
        why,
        pressed: open,
        run: () => {
          view.hiddenSheets.delete(id);
          menu.blueprint = id;
          openTool({ actions, view, menu }, 'import');
        },
      }),
      actions.register({
        id: `blueprint.remove.${id}`,
        label: () => 'blueprint.remove',
        title: () => 'blueprint.removeTitle',
        params,
        // Its open form would make it again.
        enabled: () => enabled() && !open(),
        why,
        run: () => void core.edit('set_blueprint', { id }, t('edit.blueprint.remove', params())),
      }),
    ];
  });
  return () => [...files, ...blueprints].forEach((remove) => remove());
}
