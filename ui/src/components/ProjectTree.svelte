<script lang="ts">
  // The project tree, in the project panel (spec section 7, "Layout"):
  // sections that open and close, each with its count. The layout the
  // project started from, if it has one (F-413); the parts, one line
  // each; the bought parts of the whole project; then the features and the
  // prints (F-903) of the part that is open, which is the one last in view;
  // the parameters (F-102); the files the user brought in (F-700); and what
  // the user decided for all of it (F-212). It shows the core's slices as
  // they are, and the window remembers what is folded away. Assemble mode and Print prep
  // fold the tree away below their own lists; folded, its actions stay in
  // the palette. Assemble mode has the bought parts in its list, and Print
  // prep the prints beside the assistant.
  import { getContext, untrack } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import BoughtList from './BoughtList.svelte';
  import DecisionList from './DecisionList.svelte';
  import FeatureList from './FeatureList.svelte';
  import Icon from './Icon.svelte';
  import ParameterList from './ParameterList.svelte';
  import PartList from './PartList.svelte';
  import PartPrints from './PartPrints.svelte';
  import ReferenceList from './ReferenceList.svelte';
  import StartingLayout from './StartingLayout.svelte';

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  let { prints }: {
    /** Whether the prints of the open part show here. */
    prints: boolean;
  } = $props();

  const folds = $derived(view.mode !== 'design');

  // The field for another name belongs to a row that shows: one that is
  // gone, or in a project that closed, is not waited for.
  $effect(() => {
    const target = view.renaming;
    if (!target) return;
    const part = core.parts.find((p) => p.id === target.part);
    if (!part || (target.feature !== null && !part.features.some((f) => f.id === target.feature))) untrack(() => (view.renaming = null));
  });
</script>

{#if core.project}
  {#if folds}
    <h3 class="fold">
      <button type="button" aria-expanded={view.treeOpen} aria-controls="project-tree" onclick={() => (view.treeOpen = !view.treeOpen)}>
        <Icon name={view.treeOpen ? 'chevronDown' : 'chevronRight'} size={12} />
        <span class="title">{t('prep.tree')}</span>
        <span>{core.parts.length === 1 ? t('prep.treePart') : t('prep.treeParts', { count: core.parts.length })}</span>
      </button>
    </h3>
  {/if}
  <div id="project-tree" class="tree" hidden={view.treeFolded}>
    <StartingLayout />
    <PartList />
    {#if view.mode !== 'assemble'}<BoughtList />{/if}
    <FeatureList />
    {#if prints}<PartPrints section />{/if}
    <ParameterList />
    <ReferenceList />
    <DecisionList />
  </div>
{:else}
  <p class="empty">{t('project.empty')}</p>
  <div class="start">
    <ActionButton id="project.new" variant="text" />
    <ActionButton id="project.open" variant="text" />
  </div>
{/if}

<style>
  /* The rows' own padding stands in for the panel's. */
  .tree {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin: 0 -6px;
  }
  .tree[hidden] {
    display: none;
  }
  .fold {
    margin: 0 0 6px;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .fold button {
    display: flex;
    align-items: center;
    gap: 5px;
    width: 100%;
    padding: 2px 0;
    border: 0;
    background: none;
    font: inherit;
    color: inherit;
    text-align: left;
  }
  .fold .title {
    flex: 1;
  }
  .fold .title + span {
    font-weight: 400;
  }
  .empty {
    color: var(--muted);
    margin: 0 0 10px;
  }
  .start {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 6px;
  }
  /* Raised buttons on the well, as the mockups' secondary buttons are. */
  .start :global(.tb) {
    height: 32px;
    padding: 0 12px;
    text-align: left;
    font-weight: 500;
    background: var(--card);
    border: 1px solid var(--card-line);
    border-radius: 7px;
    box-shadow: var(--elev-1);
  }
</style>
