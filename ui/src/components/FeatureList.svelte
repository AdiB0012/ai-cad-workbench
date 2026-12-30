<script lang="ts">
  // The features of the open part in their order (F-107), one line each:
  // the name, and what it is with its main size, such as "Hole Ø13", which
  // the core works out (AD-04). Why it exists is the line's tooltip, and a
  // screen reader reads that as the option's description (F-207); a feature
  // without a reason says so. While a change waits for Accept or Reject,
  // each feature it alters is marked (F-205). Click a feature to pick it,
  // double-click to edit it; the arrow keys move the pick. A double-click
  // on the name, or F2, gives another one (D-03). A right-click, or the
  // keyboard's menu key, opens its menu (F-120). The picked one's
  // properties stand below the list. A mirrored part has the features of its
  // original: the section leads there instead, and lets the part go its own
  // way (F-101). A piece of a split part lists what it has for itself, below
  // a line that names the part it is cut from (F-803).
  import { getContext, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { FeatureView, PartView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { gistText, kindName } from '../lib/gist';
  import { t } from '../lib/i18n/index.svelte';
  import { menuPoint, type EditMenu } from '../lib/menu/edit-menu.svelte';
  import { partName } from '../lib/names.svelte';
  import { changedFeatures, openedPart } from '../lib/project-tree';
  import { openRename } from '../lib/rename';
  import { keepInSight } from '../lib/reveal';
  import type { View } from '../lib/view.svelte';
  import FeatureProperties from './FeatureProperties.svelte';
  import MirroredPart from './MirroredPart.svelte';
  import RenameField from './RenameField.svelte';
  import TreeSection from './TreeSection.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const menu = getContext<EditMenu>('menu');
  const view = getContext<View>('view');

  const part = $derived(openedPart(core, view));
  /** How many features there are to change: a mirrored part has its original's (F-101). */
  const count = $derived((core.parts.find(({ id }) => id === part?.follows) ?? part)?.features.length ?? 0);
  const changes = $derived(part ? changedFeatures(core, part.id) : null);
  /** The picked feature, when it is one of this part. */
  const picked = $derived(core.selection?.part === part?.id ? core.selection?.feature.id : undefined);
  let list = $state<HTMLElement>();

  /**
   * The option the list reaches with Tab: the picked one, else the first. A
   * pick the core no longer shows, such as a feature an undo took away,
   * counts as none, so the list always keeps a tab stop.
   */
  const reachable = (feature: string, index: number) => (picked === undefined ? index === 0 : picked === feature);

  /** What the line says at its end: the mark of a waiting change goes with it, so it is read with the option. */
  function says(feature: FeatureView): string {
    const change = changes?.get(feature.id);
    return [
      feature.gist ? gistText(feature.gist) : kindName(feature),
      ...(feature.suppressed ? [t('feature.suppressedMark')] : []),
      ...(feature.intent ? [] : [t('feature.noReasonMark')]),
      ...(change === undefined ? [] : [t(change === 'removed' ? 'feature.removedMark' : 'feature.changedMark')]),
    ].join(' · ');
  }

  const optionOf = (feature: string) =>
    list?.querySelector<HTMLElement>(`[data-feature="${CSS.escape(`${part?.id}.${feature}`)}"]`);

  // A feature picked elsewhere, such as in the list of bought parts, comes
  // into sight among many.
  $effect(() => {
    const rows = list;
    if (!rows || picked === undefined || view.closed.has('features')) return;
    void tick().then(() => {
      const row = optionOf(picked);
      if (row) keepInSight(rows, row);
    });
  });

  async function pick(feature: string): Promise<void> {
    if (part) core.select(part.id, feature);
    await focus(feature);
  }

  async function focus(feature: string): Promise<void> {
    await tick();
    optionOf(feature)?.focus();
  }

  // The feature the search found and picked (NF-20).
  $effect(() => {
    const want = view.reveal;
    if (want === null || typeof want === 'string' || !('feature' in want)) return;
    untrack(() => {
      view.reveal = null;
      void focus(want.feature);
    });
  });

  /** Picks a feature for the tool bar's open form too, if it asks for one (F-902). */
  async function choose(feature: string): Promise<void> {
    await pick(feature);
    if (part) menu.onfeature?.(part.id, feature);
  }

  async function edit(feature: string): Promise<void> {
    await pick(feature);
    actions.run('properties.focus');
  }

  function rename(event: Event, feature: string): void {
    // Elsewhere in the row a double-click edits the feature.
    event.stopPropagation();
    if (part) openRename(core, view, { part: part.id, feature });
  }

  async function onmenu(event: MouseEvent, feature: string): Promise<void> {
    event.preventDefault();
    const at = menuPoint(event);
    await pick(feature);
    menu.show('feature', ...at);
  }

  function onkeydown(event: KeyboardEvent, ids: string[], index: number): void {
    const here = ids[index] ?? '';
    // F2 renames the row's feature, whatever was picked last.
    if (event.key === 'F2' && !event.ctrlKey && !event.altKey && !event.shiftKey && !event.metaKey) {
      event.preventDefault();
      rename(event, here);
      return;
    }
    const to = { ArrowDown: index + 1, ArrowUp: index - 1, Home: 0, End: ids.length - 1 }[event.key];
    const target = to === undefined ? undefined : ids[to];
    if (target !== undefined) {
      event.preventDefault();
      void pick(target);
    } else if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      if (event.key === 'Enter' && menu.bar === null && picked === here) void edit(here);
      else void choose(here);
    }
  }
</script>

{#snippet cutFrom({ name }: PartView, of: string)}
  <p class="cut">{t('split.follows', { part: name, of: partName(of) })}</p>
{/snippet}

<TreeSection section="features" of={view.closed.has('parts') ? part?.name : undefined} count={count}>
  {#if !part}
    <p class="empty">{t('tree.noPart')}</p>
  {:else if part.follows}
    <MirroredPart {part} of={part.follows} />
  {:else if part.features.length === 0}
    {#if part.piece?.number !== undefined}{@render cutFrom(part, part.piece.of)}{:else}<p class="empty">{t('tree.noFeatures')}</p>{/if}
  {:else}
    {@const ids = part.features.map((f) => f.id)}
    {#if part.piece?.number !== undefined}{@render cutFrom(part, part.piece.of)}{/if}
    <ul role="listbox" aria-label={t('project.featuresOf', { part: part.name })} bind:this={list}>
      {#each part.features as feature, index (`${part.id}.${feature.id}`)}
        {@const why = `why-${part.id}-${feature.id}`}
        {@const reason = feature.intent?.text ?? t('intent.missing')}
        {#if view.renaming?.part === part.id && view.renaming.feature === feature.id}
          <li class="renaming" role="none">
            <RenameField target={{ part: part.id, feature: feature.id }} onend={() => void focus(feature.id)} />
          </li>
        {:else}
          <li
            role="option"
            aria-label={`${feature.name} ${says(feature)}`}
            aria-describedby={why}
            aria-selected={picked === feature.id}
            tabindex={reachable(feature.id, index) ? 0 : -1}
            data-feature={`${part.id}.${feature.id}`}
            data-change={changes?.get(feature.id)}
            title={`${feature.id} · ${says(feature)}\n${reason}`}
            class:suppressed={feature.suppressed}
            class:unexplained={!feature.intent}
            onclick={() => choose(feature.id)}
            ondblclick={() => edit(feature.id)}
            oncontextmenu={(event) => onmenu(event, feature.id)}
            onkeydown={(event) => onkeydown(event, ids, index)}
          >
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <span class="name" ondblclick={(event) => rename(event, feature.id)}>{feature.name}</span>
            <span class="gist num">{says(feature)}</span>
            <span class="why" id={why}>{reason}</span>
          </li>
        {/if}
      {/each}
    </ul>
  {/if}
  {#if !part?.follows}<FeatureProperties />{/if}
</TreeSection>

<style>
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 35vh;
    overflow-y: auto;
  }
  [role='option'] {
    position: relative;
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 28px;
    padding: 0 8px 0 22px;
    border-radius: 6px;
    cursor: default;
  }
  [role='option']:hover {
    background: var(--hover);
  }
  [role='option'][aria-selected='true'] {
    background: var(--accent-soft);
    font-weight: 500;
  }
  [role='option']:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .renaming {
    padding: 2px 8px 2px 22px;
  }
  .cut {
    margin: 0;
    padding: 4px 8px 6px 22px;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  /* As wide as its words: a double-click beside them edits, one on them renames. */
  .name {
    flex: 0 1 auto;
    min-width: 35%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .gist {
    flex: 0 1 auto;
    margin-left: auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
    font-size: 12px;
    font-weight: 400;
  }
  .suppressed .name {
    text-decoration: line-through;
    color: var(--muted);
  }
  /* Its part does not rebuild until it has a reason (F-207). */
  .unexplained .gist {
    color: var(--warn);
  }
  /* What the change that waits alters, as the mockups mark it. */
  [data-change] .gist {
    color: var(--accent);
  }
  [data-change='removed'] .name {
    text-decoration: line-through;
  }
  /* For a screen reader: the tooltip shows it. */
  .why {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .empty {
    margin: 0;
    padding: 4px 8px 4px 22px;
    font-size: 12px;
    color: var(--muted);
  }
</style>
