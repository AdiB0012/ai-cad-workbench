// The actions of the kept versions and the variants (F-114). Each is a
// registered action (NF-20). The tools behind the variants are `never_ai`,
// and the versions have commands of their own, so the assistant reaches none.
import { tick } from 'svelte';
import type { Actions } from './actions';
import type { VariantView, VersionView } from './core';
import type { CoreState } from './core-state.svelte';
import { t, type MessageKey } from './i18n/index.svelte';
import { lockedBy } from './menu/design-bar';
import type { EditMenu } from './menu/edit-menu.svelte';
import { keptAt, openVariant, variantName, versionName } from './versions';
import type { Naming, View } from './view.svelte';

/** How many versions the palette offers to compare: the newest, as the rest would bury what else it lists. */
const IN_PALETTE = 9;

/** Shows the Versions tab. */
export function showVersions(view: View): void {
  view.bottomTab = 'versions';
  view.planOpen = false;
  view.expand('checks');
}

function name(view: View, naming: Naming): void {
  showVersions(view);
  view.naming = naming;
}

/** Changes over to `variant`. What is open now is kept first, by the core. */
async function changeOver(core: CoreState, view: View, variant: VariantView): Promise<void> {
  view.naming = null;
  const input = variant.id === null ? {} : { variant: variant.id };
  await core.edit('open_variant', input, t('versions.did.open', { name: variantName(variant) }));
}

/** Goes back to the version that is compared. */
async function accept(core: CoreState): Promise<void> {
  if (core.compared) await core.run('version_accept', { label: t('versions.did.back', { name: versionName(core.compared) }) });
}

/** Closes the comparison, and gives the keyboard back its row. */
async function leave(core: CoreState): Promise<void> {
  const id = core.versions.comparing?.id;
  if (!(await core.run('version_back'))) return;
  await tick();
  document.querySelector<HTMLElement>(`[data-action="version.compare.${id}"]`)?.focus();
}

/** Why no version can be held against the project now, or `null`. Another comparison gives way. */
function whyNotCompare(core: CoreState, version: VersionView): MessageKey | null {
  if (version.error !== null) return 'versions.whyUnreadable';
  if (version.same) return 'versions.whySame';
  return core.versions.comparing === null ? lockedBy(core) : null;
}

/** Registers what does not hang on a row. */
export function registerVersionActions(actions: Actions, core: CoreState, view: View): void {
  const open = () => core.project !== null && core.recovery === null;
  actions.register({
    id: 'version.keep',
    label: () => 'versions.keep',
    title: () => 'versions.keepTitle',
    enabled: open,
    run: () => name(view, { kind: 'keep' }),
  });
  actions.register({
    id: 'variant.start',
    label: () => 'versions.start',
    title: () => 'versions.startTitle',
    enabled: () => open() && lockedBy(core) === null,
    why: () => lockedBy(core),
    run: () => name(view, { kind: 'start', from: null }),
  });
  // Beside the project's name in the header: which variant is open.
  actions.register({
    id: 'variant.current',
    label: () => 'versions.openNow',
    params: () => ({ name: variantName(openVariant(core) ?? { name: null }) }),
    palette: false,
    run: () => showVersions(view),
  });
}

/**
 * Registers what each variant and each version can do, and returns what takes
 * it out again. A button keeps the action it was drawn with, so each action
 * looks up what its variant or version is now.
 */
export function registerVersionRows(actions: Actions, core: CoreState, view: View, menu: EditMenu): () => void {
  const variants = core.versions.variants.flatMap((first) => {
    const { id } = first;
    const variant = () => core.versions.variants.find((one) => one.id === id) ?? first;
    const params = () => ({ name: variantName(variant()) });
    const why = () => lockedBy(core);
    const enabled = () => why() === null;
    const key = id ?? '';
    const removes = [
      actions.register({
        id: `variant.open.${key}`,
        label: () => 'versions.open',
        title: () => (variant().open ? 'versions.isOpen' : 'versions.openTitle'),
        params,
        why,
        enabled: () => variant().open || enabled(),
        pressed: () => variant().open,
        run: () => void (variant().open || changeOver(core, view, variant())),
      }),
    ];
    if (id === null) return removes;
    removes.push(
      actions.register({
        id: `variant.rename.${key}`,
        label: () => 'versions.renameVariant',
        params,
        why,
        enabled,
        palette: false,
        run: () => name(view, { kind: 'variant', id }),
      }),
    );
    if (first.open) return removes;
    removes.push(
      actions.register({
        id: `variant.remove.${key}`,
        label: () => 'versions.remove',
        title: () => 'versions.removeTitle',
        params,
        why,
        enabled,
        palette: false,
        run: () => void core.edit('change_variant', { variant: id, remove: true }, t('versions.did.remove', params())),
      }),
    );
    return removes;
  });
  const versions = core.versions.versions.flatMap((first, i) => {
    const { id } = first;
    const version = () => core.versions.versions.find((one) => one.id === id) ?? first;
    const params = () => ({ name: versionName(version()), when: keptAt(version()) });
    const unreadable = (): MessageKey | null => (version().error === null ? null : 'versions.whyUnreadable');
    const whyNotStart = () => unreadable() ?? lockedBy(core);
    const whyNotDelete = (): MessageKey | null => {
      const { held } = version();
      return held === null ? null : `versions.whyHeld.${held}`;
    };
    return [
      actions.register({
        id: `version.compare.${id}`,
        label: () => 'versions.compare',
        title: () => 'versions.compareTitle',
        params,
        why: () => whyNotCompare(core, version()),
        enabled: () => whyNotCompare(core, version()) === null && core.pending === 0,
        pressed: () => core.versions.comparing?.id === id,
        palette: i < IN_PALETTE,
        run: () => {
          if (core.versions.comparing?.id !== id) void core.run('version_compare', { id });
        },
      }),
      actions.register({
        id: `version.start.${id}`,
        label: () => 'versions.startFrom',
        title: () => 'versions.startFromTitle',
        params,
        why: whyNotStart,
        enabled: () => whyNotStart() === null,
        palette: false,
        run: () => name(view, { kind: 'start', from: id }),
      }),
      actions.register({
        id: `version.rename.${id}`,
        label: () => 'versions.rename',
        params,
        why: unreadable,
        enabled: () => unreadable() === null,
        palette: false,
        run: () => name(view, { kind: 'version', id }),
      }),
      actions.register({
        id: `version.delete.${id}`,
        label: () => 'versions.delete',
        params,
        why: whyNotDelete,
        enabled: () => whyNotDelete() === null,
        palette: false,
        run: () => {
          menu.question = {
            command: () => core.run('version_delete', { id }),
            title: t('versions.deleteAsk', params()),
            text: t(version().printed.length > 0 ? 'versions.deletePrinted' : 'versions.deleteText'),
            yes: 'confirm.delete',
          };
          view.dialog = 'confirm';
        },
      }),
    ];
  });
  // The card over the view, while a version is compared.
  const card =
    core.compared === null
      ? []
      : [
          actions.register({
            id: 'version.back',
            label: () => 'versions.close',
            title: () => 'versions.closeTitle',
            run: () => void leave(core),
          }),
          actions.register({
            id: 'version.accept',
            label: () => 'versions.goBack',
            title: () => 'versions.goBackTitle',
            enabled: () => core.pending === 0,
            run: () => void accept(core),
          }),
        ];
  return () => [...variants, ...versions, ...card].forEach((remove) => remove());
}
