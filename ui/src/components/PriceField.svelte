<script lang="ts" generics="T extends string | number | null">
  // One field of a row of the shopping list that the user fills in: the
  // price, the pack or the supplier (F-409). Enter or leaving the field sends
  // it, one undo step; Escape puts back what is noted. What cannot be read
  // stays, with the reason below it.
  import { t, type MessageKey } from '../lib/i18n/index.svelte';

  let {
    label,
    held,
    hint = '',
    title,
    read,
    wrong,
    limit,
    align = 'right',
    send,
  }: {
    /** What the field is, for a screen reader. */
    label: string;
    /** What is noted, as the field shows it. */
    held: string;
    /** What counts while the field is empty. */
    hint?: string;
    title?: string | undefined;
    /** What the text says; `NaN` when it says nothing of the kind. */
    read: (text: string) => T;
    /** Why it cannot be read. */
    wrong?: MessageKey;
    limit?: number;
    align?: 'left' | 'right';
    /** Sends what was typed. Resolves to whether the field is done with it. */
    send: (value: T) => Promise<boolean>;
  } = $props();

  const id = $props.id();
  /** What the user typed and has not sent, or `null`. */
  let typed = $state<string | null>(null);
  const bad = $derived(typed !== null && Number.isNaN(read(typed)));
  /** The text under way to the core: Enter also ends the typing, and must not ask twice. */
  let asked = $state<string | null>(null);

  async function commit(): Promise<void> {
    if (typed === null || bad || asked === typed) return;
    const sent = typed;
    asked = sent;
    const done = await send(read(sent));
    asked = null;
    // What the core refused stays to be mended, and so does what was typed since.
    if (done && typed === sent) typed = null;
  }

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter') void commit();
    else if (event.key === 'Escape' && typed !== null) {
      typed = null;
      event.stopPropagation();
    }
  }
</script>

<input
  type="text"
  inputmode={align === 'right' ? 'decimal' : 'text'}
  autocomplete="off"
  spellcheck="false"
  aria-label={label}
  {title}
  class={align}
  maxlength={limit}
  value={typed ?? held}
  placeholder={hint}
  aria-invalid={bad}
  aria-describedby={bad ? `${id}-wrong` : undefined}
  oninput={(event) => (typed = event.currentTarget.value)}
  onchange={() => void commit()}
  {onkeydown}
/>
{#if bad && wrong}<span class="wrong" id={`${id}-wrong`} role="alert">{t(wrong)}</span>{/if}

<style>
  input {
    box-sizing: border-box;
    width: 100%;
    min-width: 0;
    padding: 3px 6px;
    font: inherit;
    font-variant-numeric: tabular-nums;
    color: var(--text);
    background: var(--panel);
    border: 1px solid var(--input-border);
    border-radius: 6px;
  }
  .right {
    text-align: right;
  }
  input::placeholder {
    color: var(--muted);
  }
  input[aria-invalid='true'] {
    border-color: var(--bad);
  }
  .wrong {
    display: block;
    margin-top: 4px;
    font-size: 12px;
    color: var(--bad);
    white-space: normal;
  }
</style>
