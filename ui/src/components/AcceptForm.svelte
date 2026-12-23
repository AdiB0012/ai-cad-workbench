<script lang="ts">
  // Accepting a warning of a print check (F-900), below its row: why, if the
  // user wants to say, and what it means. The core keeps the reason with the
  // finding, so it stands beside the row from then on. IssuesList opens and
  // sends it; Enter sends it too, and Escape closes it.
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { reasonExample, type Accepting } from '../lib/checks';
  import { t } from '../lib/i18n/index.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';

  /** The longest reason `accept_warning` takes (Appendix A, 2.28). */
  const REASON_MAX = 300;

  let { form }: { form: Accepting } = $props();

  const actions = getContext<Actions>('actions');
  const id = $props.id();

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.stopPropagation();
      actions.run('checks.accept.cancel');
    } else if (event.key === 'Enter' && event.target instanceof HTMLInputElement && !event.isComposing) {
      event.preventDefault();
      actions.run('checks.accept.submit');
    }
  }
</script>

<!-- Escape closes the form from any field inside it. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="form" role="group" aria-label={t('checks.acceptForm', { part: form.part })} {onkeydown}>
  <label for={`${id}-reason`}>{t('checks.acceptReason')} <span class="optional">{t('form.optional')}</span></label>
  <div class="line">
    <input id={`${id}-reason`} type="text" maxlength={REASON_MAX} placeholder={t(reasonExample(form.check))} bind:value={form.reason} />
    <ActionButton id="checks.accept.cancel" variant="text" tone="secondary" />
    <ActionButton id="checks.accept.submit" variant="text" tone="primary" />
  </div>
  <p>{t('checks.acceptHint')}</p>
  {#if form.answer}<EditResultLine result={form.answer} />{/if}
</div>

<style>
  .form {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-width: 640px;
  }
  .optional {
    font-size: 11px;
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  input {
    flex: 1 1 220px;
    min-width: 0;
    box-sizing: border-box;
    font: inherit;
    padding: 4px 6px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
  input:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  p {
    margin: 0;
  }
</style>
