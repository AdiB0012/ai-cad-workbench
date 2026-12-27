<script lang="ts">
  // The question before a tool that needs the user's OK, such as deleting a
  // part (F-209). Only the click here sends the call as confirmed; the core
  // refuses the tool without it.
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { EditResult } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import type { EditMenu, Question } from '../lib/menu/edit-menu.svelte';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import Modal from './Modal.svelte';
  import Notice from './Notice.svelte';
  import Working from './Working.svelte';

  let { question }: { question: Question } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');
  const menu = getContext<EditMenu>('menu');

  let sending = $state(false);
  let refused = $state.raw<EditResult | null>(null);
  /** The call did not reach the tool; `core.failure` says why. */
  let failed = $state(false);

  /** Leaves the dialog, unless another one has taken its place. */
  function close(): void {
    if (view.dialog === 'confirm') view.closeDialog();
    menu.question = null;
  }

  /** The user's way out. A call under way can no longer be taken back, so the dialog waits for its answer. */
  function cancel(): void {
    if (!sending) close();
  }

  async function yes(): Promise<void> {
    if (sending) return;
    sending = true;
    refused = null;
    if ('command' in question) {
      failed = !(await question.command());
      sending = false;
      if (!failed) close();
      return;
    }
    const { tool, input, label } = question;
    const result = await core.edit(tool, input, label, true);
    sending = false;
    failed = result === null;
    if (result?.ok) close();
    else refused = result;
  }

  $effect.pre(() => {
    const removes = [
      actions.register({
        id: 'confirm.yes',
        label: () => question.yes,
        palette: false,
        enabled: () => !sending,
        run: () => void yes(),
      }),
      actions.register({ id: 'confirm.no', label: () => 'form.cancel', palette: false, enabled: () => !sending, run: cancel }),
    ];
    return () => removes.forEach((remove) => remove());
  });
</script>

<Modal labelledby="confirm-title" onclose={cancel} class="confirm">
  <div class="frame">
    <h2 id="confirm-title">{question.title}</h2>
    <p>{question.text}</p>
    {#if refused}<EditResultLine result={refused} />{/if}
    {#if failed && core.failure}<Notice failure={core.failure} dismiss={false} />{/if}
    <div class="choices">
      <Working busy={sending} />
      <ActionButton id="confirm.no" variant="text" tone="secondary" />
      <ActionButton id="confirm.yes" variant="text" tone="primary" />
    </div>
  </div>
</Modal>

<style>
  :global(.modal.confirm) {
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
    overflow-wrap: anywhere;
  }
  p {
    margin: 0;
  }
  .choices {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 4px;
  }
  .choices :global(.btn) {
    min-height: 32px;
    padding: 5px 14px;
  }
</style>
