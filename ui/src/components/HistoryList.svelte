<script lang="ts">
  // The History tab: the project's timeline, newest first (F-213, AC-05).
  // Every change, print and export stands in it at its time, also those of
  // earlier sessions. A click on one selects what it changed, and opens the
  // conversation an assistant's came from. A step that undo or redo still
  // reaches has a button that goes there (F-205).
  //
  // A project's life may be ten thousand entries, so only the rows in sight
  // are drawn: each has the same height, and the list is as tall as all of
  // them.
  import { getContext, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { HistoryEntry } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { chatOf, dayOf, detail, fate, goToEntry, listed, maker, moment, printFailed, said, timeOf } from '../lib/history';
  import { t } from '../lib/i18n/index.svelte';
  import { partNames } from '../lib/names.svelte';
  import type { View } from '../lib/view.svelte';
  import Icon from './Icon.svelte';

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');
  const actions = getContext<Actions>('actions');

  /** The height of a row in CSS pixels, as the style below has it. */
  const ROW = 26;
  /** How many rows are drawn above and below those in sight. */
  const SPARE = 8;

  const timeline = core.timeline;
  /** An entry calls its version what it is called now. */
  const versions = $derived(core.versions.versions);
  // It asks for the timeline while the tab shows, and for its changes as they come.
  $effect(() => void timeline.follow(core.history.stamp));

  const entries = $derived(listed(timeline.entries, view.historyFilter));
  /** The step the next undo takes back. */
  const next = $derived.by(() => {
    const index = timeline.entries.map((entry) => entry.step).lastIndexOf('undo');
    return timeline.entries[index]?.id ?? null;
  });

  let scroller = $state<HTMLElement>();
  let room = $state(0);
  let top = $state(0);
  /** The entry the keyboard is at, by its id: the one row the Tab key stops at. */
  let at = $state<number | null>(null);

  const first = $derived(Math.max(0, Math.floor(top / ROW) - SPARE));
  const last = $derived(Math.min(entries.length, Math.ceil((top + room) / ROW) + SPARE));
  /** The first row in full sight: it says its day, so the list always tells which one it is at. */
  const head = $derived(Math.min(entries.length - 1, Math.ceil(top / ROW)));
  const stop = $derived.by(() => {
    const index = entries.findIndex((entry) => entry.id === at);
    return index === -1 ? head : index;
  });
  // The row with the focus stays drawn when it is scrolled away, or the keyboard would lose its place.
  const rows = $derived(
    [...new Set([...Array.from({ length: Math.max(0, last - first) }, (_, i) => first + i), ...(entries.length > 0 ? [stop] : [])])].map((index) => ({
      index,
      entry: entries[index]!,
    })),
  );

  // What is in sight stays there when a new entry comes on top. At the top the list shows the newest.
  let kept: { id: number; offset: number } | null = null;
  // Another project starts at its newest entry: the ids of two projects' entries are the same numbers.
  const folder = $derived(core.project?.folder);
  $effect.pre(() => {
    void folder;
    untrack(() => {
      kept = null;
      at = null;
    });
  });
  function onscroll(): void {
    if (!scroller) return;
    top = scroller.scrollTop;
    const index = Math.floor(top / ROW);
    const entry = entries[index];
    kept = top <= 0 || !entry ? null : { id: entry.id, offset: top - index * ROW };
  }
  $effect(() => {
    const now = entries;
    untrack(() => {
      if (!scroller) return;
      const index = kept === null ? -1 : now.findIndex((entry) => entry.id === kept!.id);
      scroller.scrollTop = index === -1 ? 0 : index * ROW + kept!.offset;
      top = scroller.scrollTop;
    });
  });

  /** Moves the keyboard to the row `index` and brings it into sight. */
  async function move(index: number): Promise<void> {
    const entry = entries[Math.max(0, Math.min(entries.length - 1, index))];
    if (!entry || !scroller) return;
    at = entry.id;
    const y = entries.indexOf(entry) * ROW;
    if (y < scroller.scrollTop) scroller.scrollTop = y;
    else if (y + ROW > scroller.scrollTop + room) scroller.scrollTop = y + ROW - room;
    onscroll();
    await tick();
    scroller.querySelector<HTMLElement>(`[data-entry="${entry.id}"] .what`)?.focus({ preventScroll: true });
  }

  function onkeydown(event: KeyboardEvent): void {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const page = Math.max(1, Math.floor(room / ROW) - 1);
    const to = {
      ArrowDown: stop + 1,
      ArrowUp: stop - 1,
      PageDown: stop + page,
      PageUp: stop - page,
      Home: 0,
      End: entries.length - 1,
    }[event.key];
    if (to === undefined) return;
    event.preventDefault();
    void move(to);
  }

  /** Whether the last click on an undo or redo button is under way: a second one would find another step. */
  let going = false;
  async function turn(entry: HistoryEntry): Promise<void> {
    if (going) return;
    going = true;
    await (entry.step === 'redo' ? core.redoTo(entry.id) : core.undoTo(entry.id));
    going = false;
  }

  // Each button is an action of its own (NF-20), but the palette lists none
  // of them: ten thousand would bury the rest, and it has undo and redo.
  $effect.pre(() => {
    const removes = rows.flatMap(({ entry }) => [
      actions.register({
        id: `history.entry.${entry.id}`,
        label: () => 'history.tab',
        palette: false,
        run: () => void goToEntry(core, view, actions, entry),
      }),
      actions.register({
        id: `history.turn.${entry.id}`,
        label: () => (entry.step === 'redo' ? 'history.goForward' : 'history.goBack'),
        params: () => ({ step: said(entry, versions) }),
        palette: false,
        enabled: () => entry.step !== null,
        run: () => void turn(entry),
      }),
    ]);
    return () => removes.forEach((remove) => remove());
  });
  $effect.pre(() =>
    actions.register({
      id: 'history.showAll',
      label: () => 'history.showAll',
      palette: false,
      run: () => (view.historyFilter = { part: null, by: 'all' }),
    }),
  );

  const icon = (entry: HistoryEntry) =>
    entry.kind === 'change' ? 'edit' : entry.kind === 'version' ? 'version' : entry.kind !== 'export' ? 'printer' : entry.slicer === null ? 'export' : 'open';

  /** The parts of `entry`: the first two by name, and how many more. */
  function where(entry: HistoryEntry): string {
    const names = partNames(entry.parts.map((touched) => touched.part));
    return names.length <= 2 ? names.join(', ') : `${names.slice(0, 2).join(', ')} +${names.length - 2}`;
  }

  /** All of an entry, for its tooltip: a row has no room for a long name. */
  function whole(entry: HistoryEntry): string {
    const parts = partNames(entry.parts.map((touched) => touched.part)).join(', ');
    const chat = chatOf(core, entry) === null ? '' : t('history.fromChat');
    return [said(entry, versions), detail(entry), parts, moment(entry.at), chat].filter(Boolean).join('\n');
  }
</script>

{#if !timeline.loaded}
  <p class="note">{t(core.project === null ? 'history.empty' : 'history.loading')}</p>
{:else if timeline.entries.length === 0}
  <p class="note">{t(timeline.reading ? 'history.loading' : 'history.empty')}</p>
{:else}
  {#if timeline.reading}<p class="note" role="status">{t('history.reading')}</p>{/if}
  {#if timeline.broken > 0}
    <p class="note">{timeline.broken === 1 ? t('history.brokenOne') : t('history.broken', { count: timeline.broken })}</p>
  {/if}
  {#if entries.length === 0}
    <p class="note">
      {t('history.noMatch')}
      <button type="button" class="link" data-action="history.showAll" onclick={() => actions.run('history.showAll')}>{t('history.showAll')}</button>
    </p>
  {:else}
    <div class="scroller" bind:this={scroller} bind:clientHeight={room} {onscroll}>
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <ol aria-label={t('history.list')} style:height={`${entries.length * ROW}px`} {onkeydown}>
        <!-- The labels, notes and names are the user's or a shared project's: they show as text (F-810). -->
        {#each rows as { index, entry } (entry.id)}
          {@const day = dayOf(entry.at)}
          {@const newDay = index === head || index === 0 || dayOf(entries[index - 1]!.at) !== day}
          {@const gone = fate(entry, versions)}
          {@const tab = index === stop ? 0 : -1}
          <li
            class={{ gone, failed: printFailed(entry) }}
            style:top={`${index * ROW}px`}
            data-entry={entry.id}
            aria-setsize={entries.length}
            aria-posinset={index + 1}
            aria-current={entry.id === next ? 'step' : undefined}
          >
            <span class={['day', { same: !newDay }]}>{day}</span>
            <time datetime={entry.at}>{timeOf(entry.at)}</time>
            <span class="icon"><Icon name={icon(entry)} size={14} /></span>
            <span class="text">
              <button
                type="button"
                class="what"
                data-action={`history.entry.${entry.id}`}
                tabindex={tab}
                title={whole(entry)}
                onfocus={() => (at = entry.id)}
                onclick={() => actions.run(`history.entry.${entry.id}`)}>{said(entry, versions)}</button
              >
              {#if detail(entry) !== ''}<span class="detail">{detail(entry)}</span>{/if}
              {#if gone}<span class="tag" title={gone.why}>{gone.text}</span>{/if}
            </span>
            <span class="where">{where(entry)}</span>
            <span class="who">{maker(entry)}{#if chatOf(core, entry) !== null}<Icon name="chat" size={12} />{/if}</span>
            <span class="turn">
              {#if entry.step !== null}
                {@const back = entry.step === 'undo'}
                <button
                  type="button"
                  class="ib"
                  data-action={`history.turn.${entry.id}`}
                  tabindex={tab}
                  aria-label={t(back ? 'history.goBack' : 'history.goForward', { step: said(entry, versions) })}
                  title={t(back ? 'history.goBackTitle' : 'history.goForwardTitle')}
                  onfocus={() => (at = entry.id)}
                  onclick={() => actions.run(`history.turn.${entry.id}`)}><Icon name={back ? 'undo' : 'redo'} size={14} /></button
                >
              {/if}
            </span>
          </li>
        {/each}
      </ol>
    </div>
  {/if}
{/if}

<style>
  .scroller {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    /* The list keeps its own place (see above). */
    overflow-anchor: none;
  }
  ol {
    position: relative;
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li {
    position: absolute;
    left: 0;
    right: 0;
    box-sizing: border-box;
    height: 26px;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 2px 0 4px;
    border-bottom: 1px solid var(--divider);
    font-size: 12.5px;
    white-space: nowrap;
  }
  li:hover {
    background: var(--hover);
  }
  .day,
  time {
    flex: none;
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    color: var(--muted);
  }
  .day {
    width: 68px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  /* It is there for a screen reader, and shows once a day. */
  .same {
    opacity: 0;
  }
  time {
    width: 52px;
    text-align: right;
  }
  .icon {
    flex: none;
    display: inline-flex;
    color: var(--muted);
  }
  .failed .icon {
    color: var(--bad);
  }
  .text {
    flex: 3 1 0;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: 8px;
  }
  .what {
    flex: 0 1 auto;
    min-width: 40px;
    overflow: hidden;
    text-overflow: ellipsis;
    padding: 0;
    border: none;
    background: none;
    color: var(--text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  /* The whole row is the button; the one at its end lies above it. */
  .what::after {
    content: '';
    position: absolute;
    inset: 0;
  }
  .what:focus-visible {
    outline: none;
  }
  .what:focus-visible::after {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
    border-radius: 4px;
  }
  .failed .what {
    color: var(--bad);
  }
  /* It makes way for the step's own words first. */
  .detail {
    flex: 0 8 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--muted);
  }
  .where {
    flex: 1 1 0;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--muted);
  }
  .who {
    flex: none;
    width: 84px;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--muted);
  }
  .tag {
    position: relative;
    flex: none;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--sunken);
    font-size: 11px;
    color: var(--muted);
  }
  .turn {
    flex: none;
    position: relative;
    width: 24px;
    display: inline-flex;
  }
  .turn .ib {
    width: 24px;
    height: 22px;
  }
  li[aria-current='step'] .what {
    font-weight: 600;
  }
  .gone .what {
    color: var(--muted);
    text-decoration: line-through;
  }
  .note {
    flex: none;
    margin: 0;
    padding: 4px;
    font-size: 12px;
    color: var(--muted);
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--accent);
    font: inherit;
    cursor: pointer;
  }
  .link:hover {
    text-decoration: underline;
  }
</style>
