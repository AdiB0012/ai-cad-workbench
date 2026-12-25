<script lang="ts">
  // A value of the model that is typed by hand: a parameter's expression or
  // a feature's input (F-107). Enter sends it, and so does leaving the field.
  // What the core refused stays in the field, beside the reason, so it can be
  // mended or sent again with Enter. Once the reason goes, as after "Keep the
  // last good state", the field shows the value that holds.
  import { getContext } from 'svelte';
  import type { EditResult } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';

  let {
    value,
    label,
    read = (text) => text.trim(),
    commit,
  }: {
    /** The value that holds, as the field shows it. */
    value: string;
    /** The field's accessible name. */
    label: string;
    /** What the typed text stands for, written as `value` is. */
    read?: (text: string) => string;
    /** Sends what {@link read} made of the text as one hand edit. */
    commit: (value: string) => Promise<EditResult | null>;
  } = $props();
  const core = getContext<CoreState>('core');

  /** The text in the field while it is not the value that holds. */
  let typed = $state<string | null>(null);
  /** The value under way to the core. */
  let sending = $state<string | null>(null);
  /** The value the core did not take, and what the window says about it: the core's answer, or the command that failed. */
  let refused = $state.raw<{ value: string; why: object | null } | null>(null);
  /** Whether the window still says why. */
  const standing = $derived(refused !== null && refused.why !== null && (refused.why === core.answer || refused.why === core.failure));

  $effect(() => {
    if (refused === null || standing || sending !== null) return;
    // What the user typed since then stays.
    if (typed !== null && read(typed) === refused.value) typed = null;
    refused = null;
  });

  /** Sends the typed value. One that was refused goes again only when the user asks for it, with Enter. */
  async function send(text: string, again: boolean): Promise<void> {
    const wanted = read(text);
    if (wanted === '' || wanted === value) {
      typed = null;
      // The value that holds is back, so nothing is refused any more.
      if (standing) core.forgetRefusal();
      return;
    }
    // Enter is a change of the field too, and then leaves it.
    if (wanted === sending || (!again && standing && wanted === refused?.value)) return;
    sending = wanted;
    const result = await commit(wanted);
    if (sending !== wanted) return;
    if (result?.ok) {
      refused = null;
      if (typed !== null && read(typed) === wanted) typed = null;
    } else {
      refused = { value: wanted, why: result === null ? core.failure : core.answer };
    }
    sending = null;
  }

  function onkeydown(event: KeyboardEvent & { currentTarget: HTMLInputElement }): void {
    if (event.key !== 'Enter' || event.isComposing) return;
    event.preventDefault();
    void send(event.currentTarget.value, true);
  }
</script>

<input
  type="text"
  spellcheck="false"
  aria-label={label}
  aria-invalid={standing}
  value={typed ?? value}
  oninput={(event) => (typed = event.currentTarget.value)}
  onchange={(event) => void send(event.currentTarget.value, false)}
  {onkeydown}
/>

<style>
  input {
    width: 100%;
    box-sizing: border-box;
    font: inherit;
    font-size: 12px;
    padding: 2px 6px;
    border: 1px solid var(--card-line);
    border-radius: 6px;
    background: var(--card);
    color: inherit;
  }
  input[aria-invalid='true'] {
    border-color: var(--bad);
  }
</style>
