<script lang="ts">
  // "What went wrong?" (F-907): the user picks what they see from pictures
  // and may add a photo, in the form that records a print. The photo stays in
  // the project. Only a later click sends it to the assistant.
  import { getContext } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { WENT_WRONG, causeName } from '../lib/print-failure';
  import type { PrintForm } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import FailurePicture from './FailurePicture.svelte';
  import Notice from './Notice.svelte';
  import PrintPhoto from './PrintPhoto.svelte';

  let { form }: { form: PrintForm } = $props();

  const core = getContext<CoreState>('core');
  /** The photo of the record the form is for, which the folder may lack. */
  const kept = $derived(core.parts.find((p) => p.id === form.part)?.prints.find((p) => p.id === form.record)?.failure?.photo ?? null);
  const photo = $derived(form.photo === null ? null : kept?.file === form.photo ? kept : { file: form.photo, missing: false });
</script>

<fieldset>
  <legend>{t('printFailure.title')}{#if form.record === null}&nbsp;<span class="optional">{t('form.optional')}</span>{/if}</legend>
  <div class="tiles">
    {#each WENT_WRONG as cause (cause)}
      <label class:picked={form.cause === cause}>
        <input type="radio" name="print-cause" value={cause} bind:group={form.cause} />
        <FailurePicture {cause} />
        <span>{causeName(cause)}</span>
      </label>
    {/each}
  </div>
</fieldset>
{#if form.cause === 'does_not_fit'}
  <p class="hint">{t('printFailure.fitHint')}</p>
{:else if form.cause !== null}
  {#if photo}<PrintPhoto {photo} />{/if}
  <div class="photo">
    <ActionButton id="print.photo.pick" variant="text" tone="secondary" />
    {#if form.photo !== null}<ActionButton id="print.photo.remove" variant="text" />{/if}
  </div>
  {#if form.photoFailure}<Notice failure={form.photoFailure} dismiss={false} />{/if}
  <p class="hint">{t('printFailure.photoHint')}</p>
{/if}

<style>
  fieldset {
    border: 0;
    margin: 0;
    padding: 0;
    min-width: 0;
  }
  legend {
    padding: 0;
    margin-bottom: 4px;
    color: var(--muted);
  }
  .optional {
    font-size: 11px;
  }
  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(78px, 1fr));
    gap: 6px;
  }
  label {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 3px;
    padding: 6px 4px;
    border: 1px solid var(--input-border);
    border-radius: 8px;
    background: var(--card);
    font-size: 11px;
    line-height: 1.25;
    text-align: center;
    cursor: pointer;
  }
  label:hover {
    border-color: var(--muted);
  }
  label.picked {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  label:has(input:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  /* The drawing and its text are the button; the radio keeps the keyboard. */
  input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    margin: 0;
    opacity: 0;
    cursor: pointer;
  }
  .photo {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .hint {
    margin: 0;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
</style>
