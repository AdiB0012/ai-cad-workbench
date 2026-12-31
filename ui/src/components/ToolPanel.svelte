<script lang="ts">
  // The panel of a form of the Design tool bar (F-902;
  // docs/architecture.md, "Design tool bar"), with the part it works on. It
  // is no modal dialog: the view and the project tree stay usable beside
  // it, and a click there fills the form.
  import type { Snippet } from 'svelte';
  import { getContext } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import { isTextField } from '../lib/keyboard';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import type { View } from '../lib/view.svelte';

  let {
    title,
    part = null,
    onpart,
    oncancel,
    lead,
    children,
  }: {
    title: string;
    /** The part the form works on, or `null` until the user picks one. */
    part?: string | null;
    /** Works on another part. A form without it makes a part, asks for one itself, or needs none. */
    onpart?: (part: string) => void;
    /** The user's way out of the form. */
    oncancel: () => void;
    /** What stands above the choice of the part. */
    lead?: Snippet;
    children: Snippet;
  } = $props();

  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');
  const view = getContext<View>('view');

  let box = $state<HTMLElement>();
  let partSelect = $state<HTMLSelectElement>();

  /** Whether the user is choosing the part, so the fields leave the focus there. */
  export function choosesPart(): boolean {
    return partSelect !== undefined && document.activeElement === partSelect;
  }

  // A click in the view picks for the form, so the focus stays in it: what
  // the user types next is its value, not a shortcut of the view.
  function onmousedown(event: MouseEvent): void {
    if (event.target instanceof HTMLCanvasElement && box?.contains(document.activeElement)) event.preventDefault();
  }

  // Escape leaves the form, also with the focus in the view. In a text field
  // elsewhere the key stays with that field.
  function onkeydown(event: KeyboardEvent): void {
    if (event.key !== 'Escape' || event.isComposing || event.defaultPrevented) return;
    // Something else stands over the form, and the key is for that.
    if (view.dialog !== null || view.problem || menu.open) return;
    if (isTextField(event.target) && !box?.contains(event.target as Node)) return;
    event.preventDefault();
    oncancel();
  }
</script>

<svelte:document {onkeydown} {onmousedown} />

<div class="form" role="dialog" aria-labelledby="design-form-title" bind:this={box}>
  <h2 id="design-form-title">{title}</h2>
  <div class="body">
    {@render lead?.()}
    {#if onpart && (core.parts.length > 1 || part === null)}
      <div class="part">
        <label for="design-part">{t('design.part')}</label>
        <select id="design-part" bind:this={partSelect} value={part ?? ''} onchange={(event) => onpart?.(event.currentTarget.value)}>
          {#if part === null}<option value="">{t('form.choose')}</option>{/if}
          {#each core.parts as { id } (id)}<option value={id}>{partName(id)}</option>{/each}
        </select>
      </div>
    {/if}
    {@render children()}
  </div>
</div>

<style>
  /* Beside the view tools, below the bar. It scrolls in a low window. */
  .form {
    --label: 84px;
    pointer-events: auto;
    flex: none;
    box-sizing: border-box;
    width: min(280px, calc(100% - 48px));
    margin-left: 48px;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 10px;
    box-shadow: var(--elev-2);
  }
  h2 {
    flex: none;
    margin: 0;
    padding: 10px 14px 0;
    font-size: 14px;
    font-weight: 600;
  }
  .body {
    min-height: 0;
    /* A row that is a hair too wide brings no second scroll bar. */
    overflow: hidden auto;
    padding: 10px 14px 12px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  /* The buttons stay in sight when the fields scroll. */
  .body :global(.choices) {
    position: sticky;
    bottom: -12px;
    margin: -4px 0 -12px;
    padding: 8px 0 12px;
    background: var(--panel);
  }
  /* A few choices side by side: the radio over each one is for the pointer, the keyboard and screen readers. */
  .body :global(.ways) {
    display: flex;
    gap: 2px;
    padding: 2px;
    background: var(--sunken);
    border-radius: 7px;
  }
  .body :global(.ways label) {
    position: relative;
    flex: 1;
    padding: 3px 8px;
    border-radius: 5px;
    text-align: center;
    color: var(--muted);
  }
  .body :global(.ways label.on) {
    background: var(--raised);
    color: var(--text);
    box-shadow: var(--elev-1);
  }
  .body :global(.ways label:focus-within) {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .body :global(.ways input) {
    position: absolute;
    inset: 0;
    margin: 0;
    opacity: 0;
    cursor: pointer;
  }
  .part {
    display: grid;
    grid-template-columns: var(--label) minmax(0, 1fr);
    align-items: center;
    gap: 2px 10px;
  }
  .part label {
    color: var(--muted);
  }
  select {
    min-width: 0;
    font: inherit;
    padding: 4px 8px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
</style>
