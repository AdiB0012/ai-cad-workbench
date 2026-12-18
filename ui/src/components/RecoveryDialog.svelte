<script lang="ts">
  // A crash left edits the project files may not hold (F-115). The user
  // restores them or keeps the files as last saved; nothing else happens to
  // the project until then, so the dialog does not close on Escape.
  import { getContext } from 'svelte';
  import type { RecoveryView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import ActionButton from './ActionButton.svelte';
  import Modal from './Modal.svelte';
  import Notice from './Notice.svelte';

  let { recovery }: { recovery: RecoveryView } = $props();
  const core = getContext<CoreState>('core');
</script>

<Modal labelledby="recovery-title" onclose={() => {}} class="recovery">
  <div class="frame">
    <h2 id="recovery-title">{t('recovery.title')}</h2>
    <p>{t('recovery.body', { name: recovery.name })}</p>
    <p class="folder">{recovery.folder}</p>
    <h3 id="recovery-edits">{t('recovery.edits')}</h3>
    <ol aria-labelledby="recovery-edits">
      {#each recovery.edits as edit, index (index)}
        <li>{edit}</li>
      {/each}
    </ol>
    {#if recovery.damaged}<p class="warn">{t('recovery.damaged')}</p>{/if}
    {#if !recovery.can_discard}<p class="warn">{t('recovery.mustRestore')}</p>{/if}
    {#if core.failure}<Notice failure={core.failure} dismiss={false} />{/if}
    <div class="choices">
      {#if recovery.can_discard}<ActionButton id="recovery.discard" variant="text" />{/if}
      <ActionButton id="recovery.restore" variant="text" />
    </div>
  </div>
</Modal>

<style>
  :global(.modal.recovery) {
    width: min(480px, calc(100vw - 32px));
  }
  .frame {
    padding: 18px 20px 16px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }
  h3 {
    margin: 4px 0 0;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  p {
    margin: 0;
  }
  .folder {
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  ol {
    margin: 0;
    padding-left: 20px;
    max-height: 160px;
    overflow: auto;
  }
  .warn {
    color: var(--warn);
  }
  .choices {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 6px;
  }
  .choices :global(.tb) {
    padding: 6px 14px;
    border: 1px solid var(--border);
  }
  .choices :global(.tb:last-child) {
    background: var(--primary-bg);
    color: var(--primary-fg);
    border-color: var(--primary-bg);
  }
</style>
