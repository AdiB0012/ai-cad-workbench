<script lang="ts">
  // The card around a form of Assemble mode (F-111, F-117): the fields, what
  // the change would do, and Apply. Before Apply it asks the core for the
  // answer the change would get, so the parts it moves are listed first
  // (F-119); nothing is committed. Apply sends the same call as one undo
  // step (F-107).
  import type { Snippet } from 'svelte';
  import { getContext, onMount, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { EditResult } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { Coalescer } from '../lib/edit/coalesce';
  import { t } from '../lib/i18n/index.svelte';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import Notice from './Notice.svelte';
  import Working from './Working.svelte';

  let {
    title,
    tool,
    input,
    was = null,
    taken = null,
    label,
    remove = null,
    tall = false,
    answered,
    children,
  }: {
    title: string;
    tool: string;
    /** The call the fields make, or `null` while one they need is empty. */
    input: object | null;
    /** The call that makes what is there now, or `null` for something new. */
    was?: object | null;
    /** The name typed for something new, when something has it: the call would replace that. */
    taken?: string | null;
    /** What the history calls the change. */
    label: string;
    /** The call that takes out what the form is about, and its name in the history. */
    remove?: { input: object; label: string; text: 'layout.remove' | 'layout.takeOut' } | null;
    /** The form is a long one: it starts at the top of the panel when it does not fit below. */
    tall?: boolean;
    /** What the form says of the answer the change would get, above its own line. */
    answered?: Snippet<[EditResult]>;
    children: Snippet;
  } = $props();

  // The next card may come before this one is gone, so each has its own actions.
  const uid = $props.id();
  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');
  let card = $state<HTMLElement>();
  let sending = $state(false);
  /** The last try did not reach the tool; `core.failure` says why. */
  let failed = $state(false);
  /** The newest answer of the core, the call it is about, and whether the call was sent and not only previewed. */
  let answer = $state.raw<{ call: string; sent: boolean; result: EditResult } | null>(null);

  /** The change the fields make, or `null` while they make none. */
  const call = $derived(input && !taken && JSON.stringify(input) !== JSON.stringify(was) ? JSON.stringify(input) : null);
  /** The answer to show: the one for the fields as they are, or else a refusal until there is a newer answer. */
  const shown = $derived(
    answer && (answer.call === call || (!answer.result.ok && (answer.sent || call !== null))) ? answer.result : null,
  );
  const live = new Coalescer<string>(async (asked) => {
    const result = await core.preview(tool, JSON.parse(asked));
    if (result && asked === call) answer = { call: asked, sent: false, result };
  });
  $effect(() => {
    // What the change would do follows the fields, and the model below them.
    void core.project?.revision;
    const asked = call;
    untrack(() => {
      failed = false;
      if (answer?.sent) answer = null;
      if (asked) live.push(asked);
      else live.drop();
    });
  });

  function close(): void {
    view.layoutForm = null;
  }

  async function send(what: object, name: string): Promise<void> {
    if (sending) return;
    sending = true;
    const form = view.layoutForm;
    const result = await core.edit(tool, $state.snapshot(what), name);
    sending = false;
    if (result?.ok) {
      if (view.layoutForm === form) view.layoutForm = (form?.kind === 'element' && form.then) || null;
    } else {
      failed = result === null;
      if (result) answer = { call: JSON.stringify(what), sent: true, result };
    }
  }

  $effect.pre(() => {
    const removes = [
      actions.register({
        id: `layout.apply.${uid}`,
        label: () => 'layout.apply',
        palette: false,
        enabled: () => call !== null && !sending,
        run: () => void (input && send(input, label)),
      }),
      actions.register({ id: `layout.cancel.${uid}`, label: () => 'form.cancel', palette: false, enabled: () => !sending, run: close }),
      actions.register({
        id: `layout.remove.${uid}`,
        label: () => remove?.text ?? 'layout.remove',
        title: () => remove?.text ?? 'layout.remove',
        palette: false,
        enabled: () => remove !== null && !sending,
        run: () => void (remove && send(remove.input, remove.label)),
      }),
    ];
    return () => removes.forEach((unregister) => unregister());
  });

  /** What the core said, and whether the panel ends before it. */
  let told = $state<HTMLElement>();
  let noRoom = $state(false);
  $effect(() => {
    if (!(shown || failed) || !told || noRoom) return;
    const panel = told.closest('.content');
    noRoom = panel !== null && told.getBoundingClientRect().bottom > panel.getBoundingClientRect().bottom;
  });

  onMount(() => {
    card?.querySelector<HTMLElement>('input, select')?.focus();
    const panel = card?.closest('.content');
    if (tall && card && panel && card.getBoundingClientRect().bottom > panel.getBoundingClientRect().bottom) card.scrollIntoView();
  });

  function onkeydown(event: KeyboardEvent): void {
    if (event.isComposing) return;
    const field = event.target instanceof HTMLInputElement || event.target instanceof HTMLSelectElement;
    if (event.key === 'Enter' && event.target instanceof HTMLInputElement) actions.run(`layout.apply.${uid}`);
    else if (event.key === 'Escape' && field && !sending) close();
    else return;
    event.preventDefault();
  }
</script>

<!-- Enter in a field applies the form and Escape leaves it, as its buttons do. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="card form" role="group" aria-label={title} bind:this={card} {onkeydown}>
  <h4>{title}</h4>
  {@render children()}
  {#if taken && !sending}<p class="hint" role="alert">{t('layout.taken', { name: taken })}</p>{/if}
  {#if shown?.ok && answered}{@render answered(shown)}{/if}
  <div class="choices">
    {#if noRoom}{@render said()}{/if}
    <Working busy={sending} />
    {#if remove}<span class="remove"><ActionButton id={`layout.remove.${uid}`} variant="text" /></span>{/if}
    <ActionButton id={`layout.cancel.${uid}`} variant="text" tone="secondary" />
    <ActionButton id={`layout.apply.${uid}`} variant="text" tone="primary" />
  </div>
  <!-- The answer comes a moment after the last key, just as the pointer is on its way to Apply. So it stands below the buttons, which stay where they are. Where that is out of sight, it stands above them: they stick to the end of the panel there, so they stay as well. -->
  {#if !noRoom}{@render said()}{/if}
</div>

{#snippet said()}
  {#if shown || (failed && core.failure)}
    <div class="said" bind:this={told}>
      {#if shown}<EditResultLine result={shown} layout />{/if}
      {#if failed && core.failure}<Notice failure={core.failure} dismiss={false} />{/if}
    </div>
  {/if}
{/snippet}

<style>
  .form {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin: 2px 0 8px;
    padding: 10px 12px;
  }
  h4 {
    margin: 0;
    font-size: 13px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .form :global(.field:not(.triple)) {
    display: grid;
    grid-template-columns: 76px minmax(0, 1fr);
    align-items: center;
    gap: 2px 8px;
    margin: 0;
    padding: 0;
    border: 0;
  }
  .form :global(.field > :first-child) {
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .form :global(.values) {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  .form :global(input[type='text']),
  .form :global(select) {
    width: 100%;
    min-width: 0;
    box-sizing: border-box;
    font: inherit;
    padding: 3px 7px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
  /* A long name in a list ends in dots, and does not widen the panel. */
  .form :global(select) {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .form :global(input[type='checkbox']) {
    justify-self: start;
    margin: 0;
  }
  .form :global(.hint) {
    grid-column: 2;
    margin: 0;
    font-size: 11px;
    color: var(--muted);
  }
  /* The buttons stay in sight when the form is longer than the panel. */
  .choices {
    position: sticky;
    bottom: -12px;
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 6px;
    margin: -4px 0 -10px;
    padding: 4px 0 10px;
    background: var(--card);
  }
  .choices :global(.btn) {
    padding: 4px 10px;
  }
  /* A long refusal scrolls in itself, so that the fields stay to be read. */
  .choices .said {
    flex: 1 0 100%;
    max-height: 96px;
    overflow-y: auto;
  }
  .remove {
    margin-right: auto;
    color: var(--bad);
  }
</style>
