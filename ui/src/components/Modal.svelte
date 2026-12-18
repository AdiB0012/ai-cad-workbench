<script lang="ts">
  // A modal dialog on the native <dialog> element: it keeps the focus inside,
  // makes the window behind it inert and closes on Escape. When it closes,
  // the focus goes back to where it was.
  import type { Snippet } from 'svelte';
  import { onMount } from 'svelte';

  let {
    label,
    labelledby,
    onclose,
    class: className = '',
    children,
  }: {
    /** The dialog's accessible name, when no heading names it. */
    label?: string;
    /** The id of the heading that names the dialog. */
    labelledby?: string;
    /** Called on Escape and on a click beside the dialog. */
    onclose: () => void;
    class?: string;
    children: Snippet;
  } = $props();

  let dialog: HTMLDialogElement | undefined = $state();

  onMount(() => {
    const opener = document.activeElement;
    dialog?.showModal();
    return () => {
      dialog?.close();
      if (opener instanceof HTMLElement && opener.isConnected) {
        opener.focus();
      }
    };
  });
</script>

<dialog
  bind:this={dialog}
  class="modal {className}"
  aria-label={label}
  aria-labelledby={labelledby}
  oncancel={(event) => {
    // The view decides when the dialog goes; the element must not close itself.
    event.preventDefault();
    onclose();
  }}
  onclick={(event) => {
    // A click on the backdrop lands on the dialog element, outside its box.
    // An empty spot inside the dialog lands there too, but inside the box.
    if (event.target !== dialog || !dialog) {
      return;
    }
    const box = dialog.getBoundingClientRect();
    const inside =
      event.clientX >= box.left && event.clientX <= box.right && event.clientY >= box.top && event.clientY <= box.bottom;
    if (!inside) {
      onclose();
    }
  }}
>
  {@render children()}
</dialog>

<style>
  .modal {
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 12px;
    background: var(--panel);
    color: var(--text);
    box-shadow: 0 12px 40px var(--shadow);
  }
  .modal::backdrop {
    background: rgb(0 0 0 / 0.25);
  }
  :global(.modal.palette) {
    width: min(560px, calc(100vw - 32px));
    margin-top: 12vh;
  }
  :global(.modal.settings) {
    width: min(760px, calc(100vw - 32px));
    height: min(520px, calc(100vh - 64px));
  }
</style>
