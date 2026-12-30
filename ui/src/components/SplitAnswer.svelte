<script lang="ts">
  // How the last split of a part went (F-803): that the app looks for the
  // cuts, what it made of the part, or why it could not. It stands where the
  // user started it: below the part in the project tree, in the Checks tab
  // and in Print prep's list, there also below one of its pieces. The
  // project tree lists what joins the pieces, so its answer leaves that out.
  import { getContext } from 'svelte';
  import type { SplitMeasure } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { wholeOf } from '../lib/pieces';
  import { fitsOnce, splitLines } from '../lib/split-text';
  import type { View } from '../lib/view.svelte';
  import EditResultLine from './EditResultLine.svelte';

  let { part, listed = false }: { part: string; listed?: boolean } = $props();

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const whole = $derived(wholeOf(core.parts, part));
  const result = $derived.by(() => {
    const { tool, input, result } = core.answer ?? {};
    return tool === 'split_part' && (input as { part?: unknown }).part === whole ? (result ?? null) : null;
  });
  const lines = $derived(result?.ok ? splitLines(result.measure as unknown as SplitMeasure, listed) : []);
</script>

{#if view.splitting === whole}
  <p class="said" role="status">{t('split.looking')}</p>
{:else if result}
  {#if lines.length > 0}
    <div class="said" role="status">
      {#each lines as line, i (i)}<p>{line}</p>{/each}
    </div>
  {/if}
  <EditResultLine result={fitsOnce(result)} />
{/if}

<style>
  .said {
    margin: 2px 0;
    font-size: 12px;
    color: var(--text);
    overflow-wrap: anywhere;
  }
  .said p {
    margin: 0;
  }
</style>
