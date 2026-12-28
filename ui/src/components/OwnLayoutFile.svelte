<script lang="ts">
  // A layout file of the user's in the window for a new project (F-413):
  // what it is, and the way to take it out of the app. The app keeps the only
  // copy it knows of, so it asks first.
  import { getContext, type Snippet, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { Failure } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import ActionButton from './ActionButton.svelte';
  import Notice from './Notice.svelte';

  let {
    file,
    locked,
    onremoved,
    children,
  }: {
    file: string;
    /** While a project is being made, nothing changes. */
    locked: boolean;
    onremoved: () => void;
    children: Snippet;
  } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const uid = $props.id();

  let asking = $state(false);
  let busy = $state(false);
  let refused = $state.raw<Failure | null>(null);
  let row = $state<HTMLElement>();

  /** The button that was clicked is gone, so the focus goes to the one in its place. */
  async function ask(now: boolean): Promise<void> {
    asking = now;
    await tick();
    row?.querySelector<HTMLElement>(`[data-action="project.new.${now ? 'keep' : 'remove'}.${CSS.escape(file)}"]`)?.focus();
  }

  async function remove(): Promise<void> {
    busy = true;
    refused = await core.removeLayout(file);
    busy = false;
    if (refused) void ask(false);
    else onremoved();
  }

  $effect.pre(() => {
    const removes = [
      actions.register({
        id: `project.new.remove.${file}`,
        label: () => 'layouts.removeAsk',
        title: () => 'layouts.removeTitle',
        params: () => ({ file }),
        palette: false,
        enabled: () => !locked && !busy,
        run: () => void ask(true),
      }),
      actions.register({ id: `project.new.removeYes.${file}`, label: () => 'layouts.remove', palette: false, enabled: () => !locked && !busy, run: () => void remove() }),
      actions.register({ id: `project.new.keep.${file}`, label: () => 'form.cancel', palette: false, enabled: () => !busy, run: () => void ask(false) }),
    ];
    return () => removes.forEach((undo) => undo());
  });
</script>

<div class="file" bind:this={row} data-layout-file={file}>
  <div class="text">{@render children()}</div>
  {#if asking}
    <div class="ask" role="group" aria-labelledby={`${uid}-ask`}>
      <p id={`${uid}-ask`}>{t('layouts.ask', { file })}</p>
      <ActionButton id={`project.new.removeYes.${file}`} variant="text" tone="primary" />
      <ActionButton id={`project.new.keep.${file}`} variant="text" tone="secondary" />
    </div>
  {:else}
    <ActionButton id={`project.new.remove.${file}`} variant="text" />
  {/if}
  {#if refused}<div class="refused"><Notice failure={refused} dismiss={false} /></div>{/if}
</div>

<style>
  .file {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 8px;
    font-size: 12px;
  }
  .text {
    flex: 1 1 160px;
    min-width: 0;
    overflow-wrap: anywhere;
    color: var(--muted);
  }
  .ask {
    flex: 1 1 100%;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--sunken);
  }
  .ask p {
    flex: 1 1 160px;
    margin: 0;
    overflow-wrap: anywhere;
  }
  .refused {
    flex: 1 1 100%;
  }
</style>
