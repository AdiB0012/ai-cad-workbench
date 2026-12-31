// How the History tab shows the timeline (F-213, AC-05): what an entry
// says, who made it and when, which entries a filter keeps, and what a
// click on one brings up.
import type { Actions } from './actions';
import type { ChangeSource, HistoryEntry, PlatePrint, SelectTarget, VersionView } from './core';
import type { CoreState } from './core-state.svelte';
import { locale, t, type MessageKey } from './i18n/index.svelte';
import { partName } from './names.svelte';
import type { View } from './view.svelte';

/** Whose entries the list shows. */
export const MAKERS = ['all', 'user', 'assistant'] as const;
export type Maker = (typeof MAKERS)[number];

/** What the list keeps: one part's entries, or all; the user's, the assistant's, or both. */
export interface HistoryFilter {
  part: string | null;
  by: Maker;
}

/** A fix the user picked is their own step; a script and another program are neither the user nor the assistant. */
const MADE_BY: Record<ChangeSource, { maker: Maker | null; label: MessageKey }> = {
  hand: { maker: 'user', label: 'history.by.user' },
  recovery: { maker: 'user', label: 'history.by.user' },
  ai_turn: { maker: 'assistant', label: 'history.by.assistant' },
  script: { maker: null, label: 'history.by.script' },
  mcp_client: { maker: null, label: 'history.by.program' },
};

/** Who made `entry`, as the list says it. */
export function maker(entry: HistoryEntry): string {
  return t(MADE_BY[entry.by].label);
}

/** The entries that `filter` keeps, newest first. */
export function listed(entries: readonly HistoryEntry[], { part, by }: HistoryFilter): HistoryEntry[] {
  return entries
    .filter(
      (entry) =>
        (by === 'all' || MADE_BY[entry.by].maker === by) && (part === null || entry.parts.some((touched) => touched.part === part)),
    )
    .reverse();
}

/** The parts the timeline tells of, by their names; `there` are the ids of those the project has now. */
export function partsIn(entries: readonly HistoryEntry[], there: ReadonlySet<string>): { id: string; name: string; there: boolean }[] {
  const ids = new Set(entries.flatMap((entry) => entry.parts.map((touched) => touched.part)));
  return [...ids]
    .map((id) => ({ id, name: partName(id), there: there.has(id) }))
    .sort((a, b) => Number(b.there) - Number(a.there) || a.name.localeCompare(b.name, locale()));
}

/** How many pieces the print of a plate was, and how many of them failed (F-511). */
function piecesIn(prints: PlatePrint[]): { count: number; failed: number } {
  const sum = (some: PlatePrint[]) => some.reduce((all, { pieces }) => all + pieces, 0);
  return { count: sum(prints), failed: sum(prints.filter(({ result }) => result === 'failed')) };
}

/** Whether `entry` tells of a print of which something failed. */
export function printFailed(entry: HistoryEntry): boolean {
  if (entry.kind === 'plate') return piecesIn(entry.prints).failed > 0;
  return entry.kind === 'print' && entry.result === 'failed';
}

/** What an entry says: the step as it was called when it was made, what became of a print, where a file went, or which of the kept `versions` it is about. */
export function said(entry: HistoryEntry, versions: readonly VersionView[] = []): string {
  switch (entry.kind) {
    case 'change':
      return entry.label === '' ? t('history.change') : entry.label;
    case 'print':
      if ((entry.pieces ?? 1) > 1) return t(entry.result === 'ok' ? 'history.printedPieces' : 'history.failedPieces', { count: entry.pieces ?? 1 });
      return t(entry.result === 'ok' ? 'history.printed' : 'history.printFailed');
    case 'plate': {
      const { plate } = entry;
      const { failed, count } = piecesIn(entry.prints);
      if (failed === 0) return t('history.plate', { plate });
      return failed === count ? t('history.plateAllFailed', { plate }) : t('history.plateFailed', { plate, failed, count });
    }
    case 'test_piece':
      return t('history.testPiece');
    case 'version':
      return t('history.version', { name: versions.find((version) => version.id === entry.version)?.name ?? entry.name });
    case 'export':
      if (entry.tool === 'export_test_piece') return entry.slicer === null ? t('history.exportedTestPiece') : t('history.openedTestPiece', { slicer: entry.slicer });
      if (entry.tool === 'start_print') return entry.slicer === null ? t('history.sliced') : t('history.sent', { program: entry.slicer });
      if (entry.tool === 'export_shopping_list') return t('history.exportedList', { format: t(entry.format === 'xlsx' ? 'shopping.xlsx' : 'shopping.csv') });
      if (entry.slicer !== null) return t('history.opened', { slicer: entry.slicer });
      if (entry.format !== null) return t('history.exported', { format: entry.format === 'glb' ? t('export.name.glb') : entry.format.toUpperCase() });
      return t('history.exportedSlicer');
  }
}

/** What stands beside it in grey: a print's note, or an exported file. */
export function detail(entry: HistoryEntry): string {
  if (entry.kind === 'print' || entry.kind === 'plate' || entry.kind === 'test_piece') return entry.note ?? '';
  if (entry.kind === 'export') return entry.file?.split('/').at(-1) ?? '';
  return '';
}

/** What became of a step that the model does not hold, or of a version that is gone, and why; `null` for one that is there. */
export function fate(entry: HistoryEntry, versions: readonly VersionView[] = []): { text: string; why: string } | null {
  if (entry.kind === 'version') {
    const there = versions.some((version) => version.id === entry.version);
    return there ? null : { text: t('history.versionDeleted'), why: t('history.versionDeletedTitle') };
  }
  if (entry.lost) return { text: t('history.lost'), why: t('history.lostTitle') };
  if (entry.undone === null) return null;
  return { text: t('history.undone'), why: t('history.undoneTitle', { when: moment(entry.undone) }) };
}

function dateOf(at: string): Date | null {
  const date = new Date(at);
  return Number.isNaN(date.getTime()) ? null : date;
}

/** Whole days between two moments, by the computer's calendar. */
function daysBetween(from: Date, to: Date): number {
  const midnight = (date: Date) => Date.UTC(date.getFullYear(), date.getMonth(), date.getDate());
  return Math.round((midnight(to) - midnight(from)) / 86_400_000);
}

/** The day of a moment: today, yesterday, or the date, with the year when it is another one. Empty for a time that does not read. */
export function dayOf(at: string, now: Date = new Date(), lang: string = locale()): string {
  const date = dateOf(at);
  if (date === null) return '';
  const days = daysBetween(date, now);
  if (days === 0) return t('history.today');
  if (days === 1) return t('history.yesterday');
  const year = date.getFullYear() === now.getFullYear() ? {} : ({ year: 'numeric' } as const);
  return new Intl.DateTimeFormat(lang, { day: 'numeric', month: 'short', ...year }).format(date);
}

/** The time of day of a moment. */
export function timeOf(at: string, lang: string = locale()): string {
  const date = dateOf(at);
  return date === null ? '' : new Intl.DateTimeFormat(lang, { timeStyle: 'short' }).format(date);
}

/** A moment in full, for a tooltip. */
export function moment(at: string, lang: string = locale()): string {
  const date = dateOf(at);
  return date === null ? at : new Intl.DateTimeFormat(lang, { dateStyle: 'full', timeStyle: 'medium' }).format(date);
}

/** What a click on `entry` selects: what it changed, in the parts the project still has. `null` when none is left. */
export function changedBy(entry: HistoryEntry, there: ReadonlySet<string>): SelectTarget | null {
  const changed = entry.parts.filter((touched) => there.has(touched.part));
  return changed.length === 0 ? null : { changed };
}

/** The conversation `entry` came from, while the project still has it. */
export function chatOf(core: CoreState, entry: HistoryEntry): string | null {
  return core.chats.items.some((item) => item.id === entry.chat && item.error === null) ? entry.chat : null;
}

/**
 * Brings up what `entry` was about: shows the kept versions; or selects what it changed, with the view on
 * the part when it is one, or shows the parameter it set; and opens the
 * conversation it came from (D-11).
 */
export async function goToEntry(core: CoreState, view: View, actions: Actions, entry: HistoryEntry): Promise<void> {
  if (entry.kind === 'version') {
    actions.run('checks.showVersions');
    return;
  }
  const target = changedBy(entry, new Set(core.parts.map((part) => part.id)));
  const parameter = entry.parameters.find((name) => core.parameters.some((p) => p.name === name));
  if (target !== null && 'changed' in target) {
    // The selection comes first: it is sent before the conversation, whose refusal the window then says.
    void core.selectTarget(target, false);
    const [only, ...others] = target.changed;
    if (only && others.length === 0) view.frame(only.part, null);
  } else if (parameter !== undefined) {
    view.show({ parameter });
  }
  const chat = chatOf(core, entry);
  if (chat === null) return;
  view.showAssistant();
  if (chat === core.chats.current || (await core.openChat(chat)) || core.failure?.code !== 'chat_unsaved') return;
  // The conversation shown cannot be written: the menu asks before the user leaves it.
  core.dismissFailure();
  actions.run(`chat.open.${chat}`);
}
