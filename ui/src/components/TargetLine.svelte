<script lang="ts">
  // The "made for" line of a part, or of the project (F-800): a button that
  // opens the target picker beside it. The whole line is its tooltip, where
  // the panel cuts it off. Of a part the user buys it says that instead
  // (F-404).
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { MadeFor } from '../lib/core';
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import { madeForLine, whoseLine } from '../lib/target';
  import type { View } from '../lib/view.svelte';
  import Icon from './Icon.svelte';

  let {
    part,
    made,
    bought = false,
    place,
  }: {
    /** The part, or `null` for the project. */
    part: string | null;
    made: MadeFor | null;
    bought?: boolean;
    /** In the project tree the part's name and "own target" stand above the line; the viewport's line says whose it is. */
    place: 'tree' | 'viewport';
  } = $props();

  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');
  const id = $derived(part === null ? 'target.choose' : `target.choose.${part}`);
  const said = $derived(bought ? t('part.buy') : null);
  const full = $derived(said !== null && part !== null ? t('target.boughtOf', { part: partName(part) }) : whoseLine(part, made, t));
</script>

<button
  type="button"
  class={['line', place]}
  class:broken={!bought && made !== null && made.target === null}
  data-action={id}
  data-target-line={place}
  aria-haspopup="dialog"
  aria-expanded={view.targetPicker?.part === part}
  aria-label={full}
  title={t('target.lineTitle', { line: full })}
  onclick={() => actions.run(id)}
>
  {#if place === 'viewport'}
    <Icon name="printer" size={13} />
    {#if made && !bought}<span class="whose">{part === null ? t('target.madeFor') : t('target.madeForOf', { part: partName(part) })}</span>{/if}
  {/if}
  <span class="what">{place === 'viewport' && (bought || !made) ? full : (said ?? (made ? madeForLine(made, t) : t('target.none')))}</span>
</button>

<style>
  .line {
    display: flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    box-sizing: border-box;
    padding: 2px 6px;
    border: 0;
    border-radius: 6px;
    background: none;
    font-size: 12px;
    color: var(--muted);
    text-align: left;
  }
  .line:hover,
  .line[aria-expanded='true'] {
    background: var(--hover);
  }
  .line:focus-visible {
    outline-offset: -2px;
  }
  /* The tree's lines begin where the part's name does. */
  .tree {
    margin-left: -6px;
    max-width: calc(100% + 6px);
  }
  /* A narrow panel must not hide the material: the line may take two rows. */
  .tree .what {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    white-space: normal;
  }
  .viewport {
    position: absolute;
    left: 8px;
    bottom: 8px;
    max-width: calc(100% - 16px);
  }
  .viewport .what {
    color: var(--text);
  }
  /* A long part name gives way to what the part is made for. */
  .whose {
    flex: 0 20 auto;
    min-width: 6em;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .what {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .broken .what {
    color: var(--bad);
  }
</style>
