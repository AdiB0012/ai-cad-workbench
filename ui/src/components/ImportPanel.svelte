<script lang="ts">
  // The Design tool bar's Import (F-700, F-704; docs/architecture.md,
  // "Files brought in"): the user picks a file in the system's dialog, the
  // core reads it and looks at it, and the form for what it is follows: a
  // model or a drawing goes into a part, an image onto a plane. Nothing of the
  // project changes before the user adds it. The list of imported files
  // opens the form of a blueprint there is here, too.
  import { getContext, onMount, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { Failure, PickedFile } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { KINDS } from '../lib/menu/imports';
  import ActionButton from './ActionButton.svelte';
  import BlueprintForm from './BlueprintForm.svelte';
  import DrawingForm from './DrawingForm.svelte';
  import ImportForm from './ImportForm.svelte';
  import Notice from './Notice.svelte';
  import ToolPanel from './ToolPanel.svelte';

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');

  /** The blueprint the list asked to change, or `null` for a new file. */
  const laid = untrack(() => core.imports.blueprints.find((b) => b.id === menu.blueprint) ?? null);
  menu.blueprint = null;

  let read = $state.raw<PickedFile | null>(null);
  let picking = $state(false);
  let failure = $state.raw<Failure | null>(null);
  /** The form is gone: a late answer of the picker opens nothing. */
  let gone = false;

  /** Asks for a file. A cancelled dialog leaves what is there, and without a file yet there is nothing to do here. */
  async function pick(): Promise<void> {
    if (picking) return;
    picking = true;
    failure = null;
    const answer = await core.pickImport(t('import.pickTitle'), t('import.pickKinds', { kinds: KINDS }));
    if (gone) return;
    picking = false;
    if (answer === null) {
      if (read === null) close();
    } else if ('code' in answer) {
      failure = answer;
    } else {
      // The form of the file before leaves first: both have the same buttons.
      read = null;
      await tick();
      read = answer;
    }
  }

  function close(): void {
    menu.bar = null;
  }

  $effect.pre(() => {
    const removes = [
      actions.register({ id: 'import.pick', label: () => 'import.another', palette: false, enabled: () => !picking && !menu.sending, run: () => void pick() }),
      actions.register({ id: 'import.close', label: () => (read?.restored ? 'import.done' : 'form.cancel'), palette: false, run: close }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  onMount(() => {
    if (laid === null) void pick();
    return () => (gone = true);
  });
</script>

{#if laid !== null}
  <BlueprintForm {laid} picked={null} />
{:else if read === null || read.restored || failure !== null}
  <ToolPanel title={t('import.title')} oncancel={close}>
    {#if failure}
      <Notice {failure} dismiss={false} />
    {:else if read}
      <p role="status">{t('import.restored', { file: read.name })}</p>
    {:else}
      <p role="status">{t('import.reading', { kinds: KINDS })}</p>
    {/if}
    <div class="choices">
      <ActionButton id="import.close" variant="text" tone={read ? 'primary' : 'secondary'} />
      {#if failure}<ActionButton id="import.pick" variant="text" tone="primary" />{/if}
    </div>
  </ToolPanel>
{:else}
  {#key read.file}
    {#if read.size_px}<BlueprintForm laid={null} picked={{ ...read, size_px: read.size_px }} />{:else if read.drawing}<DrawingForm picked={{ ...read, drawing: read.drawing }} />{:else}<ImportForm picked={read} />{/if}
  {/key}
{/if}

<style>
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .choices {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
  .choices :global(.btn) {
    min-height: 32px;
    padding: 5px 14px;
  }
</style>
