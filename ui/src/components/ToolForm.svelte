<script lang="ts">
  // The short form of a tool from the right-click menu (F-120;
  // docs/architecture.md, "Right-click menu"): a dialog with the selection
  // filled in, which asks for the rest.
  import { getContext } from 'svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { toolName } from '../lib/menu/actions';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import type { ToolForm } from '../lib/menu/forms';
  import { selectionLabel } from '../lib/selection-label';
  import type { View } from '../lib/view.svelte';
  import Modal from './Modal.svelte';
  import ToolFields from './ToolFields.svelte';

  let { form }: { form: ToolForm } = $props();

  const view = getContext<View>('view');
  const menu = getContext<EditMenu>('menu');

  let fields = $state<ToolFields>();
  const what = $derived(
    form.target.references.map((reference) =>
      selectionLabel({ part: form.target.part, kind: 'face' in reference ? 'face' : 'edge', reference }),
    ),
  );

  /** Leaves the dialog, unless another one has taken its place. */
  function close(): void {
    if (view.dialog === 'tool') view.closeDialog();
    menu.form = null;
  }
</script>

<Modal labelledby="tool-title" onclose={() => fields?.cancel()} class="tool">
  <div class="frame">
    <h2 id="tool-title">{toolName(form.tool.name)}</h2>
    <ul class="what" aria-label={t('selection.panel')}>
      {#each what as line, i (i)}<li>{line}</li>{/each}
    </ul>
    <ToolFields
      bind:this={fields}
      {form}
      scope="tool"
      onclose={close}
      onquestion={(question) => {
        menu.question = question;
        view.dialog = 'confirm';
        menu.form = null;
      }}
    />
  </div>
</Modal>

<style>
  :global(.modal.tool) {
    width: min(400px, calc(100vw - 32px));
  }
  .frame {
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }
  .what {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 96px;
    overflow-y: auto;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
</style>
