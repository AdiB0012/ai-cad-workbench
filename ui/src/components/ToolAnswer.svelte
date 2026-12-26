<script lang="ts">
  // What stands below the fields of an import form, however far they scroll:
  // the core's answer to the values as they are, why the form cannot send
  // them now, and its buttons.
  import { getContext, type Snippet } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { lockedBy } from '../lib/menu/design-bar';
  import type { Draft } from '../lib/menu/draft.svelte';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import Notice from './Notice.svelte';
  import Working from './Working.svelte';

  let { draft, children, height = $bindable(0) }: { draft: Draft; children?: Snippet; height?: number } = $props();

  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');
  const locked = $derived(lockedBy(core));
</script>

<div class="choices" bind:offsetHeight={height}>
  <div class="answer">
    {#if draft.shown?.result}<EditResultLine result={draft.shown.result} />{/if}
    {#if draft.shown && !draft.shown.result && core.failure}<Notice failure={core.failure} dismiss={false} />{/if}
    {@render children?.()}
    {#if locked}<p class="hint" role="status">{t(locked)}</p>{/if}
  </div>
  <div class="buttons">
    <Working busy={menu.sending} />
    <ActionButton id="design.import.cancel" variant="text" tone="secondary" />
    <ActionButton id="design.import.apply" variant="text" tone="primary" />
  </div>
</div>

<style>
  .choices {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  /* Room for a line, so the first answer moves nothing. */
  .answer {
    min-height: 19px;
  }
  .hint {
    margin: 0;
    font-size: 11px;
    color: var(--muted);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
  .buttons :global(.btn) {
    min-height: 32px;
    padding: 5px 14px;
  }
</style>
