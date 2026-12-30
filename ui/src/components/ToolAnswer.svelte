<script lang="ts">
  // What stands below the fields of a form that has a draft, however far they scroll:
  // the core's answer to the values as they are, why the form cannot send
  // them now, and its buttons.
  import { getContext, type Snippet } from 'svelte';
  import type { EditResult } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { lockedBy } from '../lib/menu/design-bar';
  import type { Draft } from '../lib/menu/draft.svelte';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import Notice from './Notice.svelte';
  import Working from './Working.svelte';

  let {
    draft,
    of = 'design.import',
    brief = false,
    working,
    said = (result) => result,
    children,
    height = $bindable(0),
  }: {
    draft: Draft;
    /** What the ids of the buttons' actions start with: `apply` and `cancel`, and `look` where the user asks for the preview. */
    of?: string;
    /** Says of the core's answer only why it refuses: the form itself says the rest. */
    brief?: boolean;
    /** What to say while the core works, where it takes long. */
    working?: string;
    /** The core's answer as the form words it. */
    said?: (result: EditResult) => EditResult;
    children?: Snippet;
    height?: number;
  } = $props();

  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');
  const locked = $derived(lockedBy(core));
</script>

<div class="choices" bind:offsetHeight={height}>
  <div class="answer">
    {#if draft.shown?.result && !(brief && draft.shown.result.ok)}<EditResultLine result={said(draft.shown.result)} />{/if}
    {#if draft.shown && !draft.shown.result && core.failure}<Notice failure={core.failure} dismiss={false} />{/if}
    {@render children?.()}
    {#if working !== undefined}<Working busy={draft.looking || menu.sending} text={working} />{/if}
    {#if locked}<p class="hint" role="status">{t(locked)}</p>{/if}
  </div>
  <div class="buttons">
    {#if working === undefined}<Working busy={menu.sending} />{/if}
    <ActionButton id={`${of}.cancel`} variant="text" tone="secondary" />
    {#if draft.onAsk}<ActionButton id={`${of}.look`} variant="text" tone="secondary" />{/if}
    <ActionButton id={`${of}.apply`} variant="text" tone="primary" />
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
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 8px;
  }
  .buttons :global(.btn) {
    min-height: 32px;
    padding: 5px 14px;
  }
</style>
