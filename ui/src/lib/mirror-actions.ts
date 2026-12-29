// The actions of mirrored parts (F-101), one of each for every part they
// are for, so the palette and the project tree have them (NF-20): make the
// other side of a part, change the plane and the texts of a mirrored one, let
// it go its own way, and the ways between the two.
import type { Actions } from './actions';
import type { PartView, Selected } from './core';
import type { CoreState } from './core-state.svelte';
import { t, type MessageKey } from './i18n/index.svelte';
import { lockedBy, openMirror } from './menu/design-bar';
import type { EditMenu } from './menu/edit-menu.svelte';
import { canMirror, onOriginal } from './menu/mirror';
import { partName } from './names.svelte';
import type { View } from './view.svelte';

export function registerMirrorActions(actions: Actions, core: CoreState, view: View, menu: EditMenu): () => void {
  const why = (): MessageKey | null => lockedBy(core) ?? (menu.sending ? 'design.sending' : null);
  const enabled = () => core.recovery === null && why() === null && core.tools.some(({ name }) => name === 'mirror_part');
  const window = { actions, view, menu };
  const isOpen = (of: string, image: string | null) => menu.bar === 'mirrored' && menu.mirror?.of === of && menu.mirror.image === image;
  /** Selects the part whole, which opens it in the project tree. */
  const show = (part: string) => {
    view.showTree('parts');
    void core.selectTarget({ part: { part } }, false);
  };

  const own = (part: PartView): (() => void)[] =>
    canMirror(part)
      ? [
          actions.register({
            id: `mirror.open.${part.id}`,
            label: () => 'mirror.open',
            title: () => 'mirror.openTitle',
            params: () => ({ part: partName(part.id) }),
            enabled,
            why,
            pressed: () => isOpen(part.id, null),
            run: () => openMirror(window, part.id, null),
          }),
        ]
      : [];
  const image = ({ id }: PartView, of: string): (() => void)[] => {
    const params = () => ({ part: partName(id), of: partName(of) });
    return [
      actions.register({ id: `mirror.original.${id}`, label: () => 'mirror.original', title: () => 'mirror.originalTitle', params, run: () => show(of) }),
      actions.register({ id: `mirror.image.${id}`, label: () => 'mirror.image', title: () => 'mirror.imageTitle', params, run: () => show(id) }),
      actions.register({
        id: `mirror.settings.${id}`,
        label: () => 'mirror.settings',
        title: () => 'mirror.settingsTitle',
        params,
        enabled,
        why,
        pressed: () => isOpen(of, id),
        run: () => openMirror(window, of, id),
      }),
      actions.register({
        id: `mirror.free.${id}`,
        label: () => 'mirror.free',
        title: () => 'mirror.freeTitle',
        params,
        enabled,
        why,
        run: () => void core.edit('mirror_part', { part: id }, t('edit.freeMirror', { part: partName(id) })),
      }),
      actions.register({
        id: `mirror.there.${id}`,
        label: () => 'mirror.there',
        title: () => 'mirror.thereTitle',
        params,
        enabled: () => pickedOn(core, id) !== null,
        run: () => {
          const picked = pickedOn(core, id);
          if (picked) void core.selectTarget(onOriginal(picked, of, core.meshes), false);
        },
      }),
    ];
  };
  const removes = core.parts.flatMap((part) => (part.follows === undefined ? own(part) : image(part, part.follows)));
  return () => removes.forEach((remove) => remove());
}

/** What the right-click menu offers for the one thing that is selected, by the ids of the actions: none for a part that nobody makes (F-120). */
export function mirrorEntries(actions: Actions, core: CoreState): string[] {
  const [only, more] = core.selectedRefs;
  if (!only || more) return [];
  const ids = only.kind === 'part' ? ['open', 'settings', 'free'] : ['there'];
  return ids.map((id) => `mirror.${id}.${only.part}`).filter((id) => actions.has(id));
}

/** What is picked on the mirrored part `part`: a face or an edge in the view, else a feature. `null` for the part as a whole, or nothing. */
export function pickedOn(core: CoreState, part: string): Selected | null {
  const [only, more] = core.selectedRefs;
  if (only && !more && only.part === part && only.reference !== null) return only;
  const { selection } = core;
  return selection?.part === part ? { part, kind: 'feature', reference: { feature: selection.feature.id } } : null;
}
