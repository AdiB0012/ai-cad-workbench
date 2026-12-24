<script lang="ts">
  // One section of the project tree. The window remembers which ones the
  // user folded away, and the core keeps that for the next start.
  import { getContext, type Snippet } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { TreeSection } from '../lib/core';
  import { sectionTitle } from '../lib/project-tree';
  import type { View } from '../lib/view.svelte';
  import PanelSection from './PanelSection.svelte';

  let {
    section,
    of,
    count,
    extra,
    children,
  }: {
    section: TreeSection;
    /** The part it is about, where only one has its rows here. */
    of?: string;
    count: number;
    extra?: Snippet;
    children: Snippet;
  } = $props();

  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');
  const action = $derived(`tree.section.${section}`);
</script>

<PanelSection
  id={`tree-${section}`}
  title={sectionTitle(section)}
  {of}
  {count}
  open={!view.closed.has(section)}
  {action}
  ontoggle={() => actions.run(action)}
  {extra}
  {children}
/>
