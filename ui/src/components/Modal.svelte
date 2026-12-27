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
  let pressedOnBackdrop = false;

  /**
   * Whether a pointer event is on the backdrop. The backdrop's events land
   * on the dialog element, outside its box; an empty spot inside the dialog
   * lands there too, but inside the box.
   */
  function onBackdrop(event: MouseEvent): boolean {
    if (!dialog || event.target !== dialog) {
      return false;
    }
    const box = dialog.getBoundingClientRect();
    return event.clientX < box.left || event.clientX > box.right || event.clientY < box.top || event.clientY > box.bottom;
  }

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
  onpointerdown={(event) => (pressedOnBackdrop = onBackdrop(event))}
  onclick={(event) => {
    // Only a press and a release both on the backdrop close the dialog. A
    // text selection dragged out of the box also ends on the backdrop.
    if (pressedOnBackdrop && onBackdrop(event)) {
      onclose();
    }
    pressedOnBackdrop = false;
  }}
>
  {@render children()}
</dialog>

<style>
  /* The top layer: above everything, with the deepest shadow. */
  .modal {
    padding: 0;
    border: 1px solid var(--card-line);
    border-radius: 12px;
    background: var(--panel);
    color: var(--text);
    box-shadow:
      var(--elev-2),
      0 12px 40px var(--shadow);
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
    height: min(720px, calc(100vh - 64px));
  }
  :global(.modal.gallery) {
    width: min(1040px, calc(100vw - 32px));
    max-width: none;
    max-height: calc(100vh - 48px);
  }
  /* The library is a view of its own: it takes the window but for an edge. */
  :global(.modal.library) {
    width: min(1480px, calc(100vw - 48px));
    height: min(1000px, calc(100vh - 48px));
    max-width: none;
    max-height: none;
  }
</style>
