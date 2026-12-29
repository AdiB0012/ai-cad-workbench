// The actions of the files the user brought in (F-700, F-704, F-709), one
// of each for every file, model and blueprint, so the palette lists them while the
// project panel is closed (NF-20). The window shows them in the project
// panel's section "Imported files".
import type { Actions } from './actions';
import type { CoreState } from './core-state.svelte';
import { t } from './i18n/index.svelte';
import { lockedBy, openOver, openTool } from './menu/design-bar';
import type { EditMenu } from './menu/edit-menu.svelte';
import { fullName, readable } from './names.svelte';
import { fileName, importsOf } from './references';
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
  // F-704: one for each imported model, wherever it stands.
  const bodies = core.parts.flatMap(({ id: part }) =>
    importsOf(core, part).map(({ id: feature }) =>
      actions.register({
        id: `reference.body.${part}.${feature}`,
        label: () => 'over.open',
        title: () => 'over.openTitle',
        params: () => ({ model: fullName(part, feature) }),
        enabled: () => enabled() && core.tools.some(({ name }) => name === 'add_body_over'),
        why,
        pressed: () => menu.bar === 'over' && menu.over?.part === part && menu.over.feature === feature,
        run: () => openOver({ actions, view, menu }, part, feature),
      }),
    ),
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
  return () => [...files, ...bodies, ...blueprints].forEach((remove) => remove());
}
