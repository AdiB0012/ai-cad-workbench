// The projects opened last (ACW-96), as the start page and the project menu
// in the header show them. The core keeps the list on this computer; the
// window only shows it and sends what the user picks.
import type { Actions } from './actions';
import { chatHeld } from './chats';
import type { RecentItem } from './core';
import type { CoreState } from './core-state.svelte';
import { t, type MessageKey } from './i18n/index.svelte';

/** How many of the projects the command palette offers, as the digit keys pick them. */
const IN_PALETTE = 9;

/** The folder above `folder`, by its name alone, or an empty text at the top of a drive. */
export function parentName(folder: string): string {
  return folder.split(/[\\/]+/).filter(Boolean).at(-2) ?? '';
}

/** What the lists call each project: its name, with the folder above it where two have the same one. */
export function recentNames(items: RecentItem[]): Map<string, string> {
  const count = new Map<string, number>();
  for (const { name } of items) count.set(name, (count.get(name) ?? 0) + 1);
  return new Map(
    items.map(({ folder, name }) => {
      const parent = (count.get(name) ?? 0) > 1 ? parentName(folder) : '';
      return [folder, parent === '' ? name : `${name} (${parent})`];
    }),
  );
}

/**
 * Whether the start page takes the window: no project is open and there are
 * some to go on with. The first-run guide goes first, and so does a recovery
 * that waits for the user.
 */
export function showsStart(core: CoreState): boolean {
  return core.project === null && core.recovery === null && !core.firstRun.open && core.recent.items.length > 0;
}

/** Why another project cannot be opened with one click now: it would throw away what the assistant does, or what waits. */
export function switchHeld(core: CoreState): MessageKey | null {
  if (core.recovery) return 'failure.recovery_waiting';
  return chatHeld(core.chat) ?? (core.previewed === null ? null : `failure.${core.previewed}_waiting`);
}

/**
 * Registers opening, looking for and removing each recent project, so the
 * palette has them too (NF-20), and returns what takes them out again.
 */
export function registerRecentActions(actions: Actions, core: CoreState): () => void {
  const { items } = core.recent;
  const names = recentNames(items);
  const removes = items.flatMap(({ folder, missing }, i) => {
    const params = () => ({ name: names.get(folder) ?? '' });
    const current = () => core.project?.folder === folder;
    return [
      actions.register({
        id: `recent.open.${folder}`,
        label: () => 'recent.open',
        params,
        palette: i < IN_PALETTE,
        enabled: () => !current() && core.openingRecent === null && switchHeld(core) === null,
        why: () => switchHeld(core),
        run: () => void core.openRecent(folder),
      }),
      actions.register({
        id: `recent.find.${folder}`,
        label: () => 'recent.find',
        title: () => 'recent.findTitle',
        params,
        palette: missing,
        enabled: () => switchHeld(core) === null,
        why: () => switchHeld(core),
        run: () => void core.findRecent(folder, t('recent.pick', params())),
      }),
      actions.register({
        id: `recent.remove.${folder}`,
        label: () => 'recent.remove',
        title: () => 'recent.removeTitle',
        params,
        palette: i < IN_PALETTE,
        run: () => void core.removeRecent(folder),
      }),
    ];
  });
  return () => removes.forEach((remove) => remove());
}
