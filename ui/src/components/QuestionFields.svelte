<script lang="ts">
  // The questions the assistant asks, each with its proposed answer and the
  // field for the user's own (F-203). A blank field takes the proposal. The
  // model wrote the questions and options: they show as text (F-810).
  import type { ChatQuestion } from '../lib/core';
  import { t } from '../lib/i18n/index.svelte';
  import { TEXT_MAX } from '../lib/project-plan';

  let {
    items,
    of,
    answers = $bindable(),
    onenter,
  }: {
    items: ChatQuestion[];
    /** Whose questions they are, for the ids of their fields. */
    of: string;
    /** What the user typed, one for each question. */
    answers: string[];
    onenter: () => void;
  } = $props();

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing) {
      event.preventDefault();
      onenter();
    }
  }
</script>

{#each items as item, i (i)}
  <div class="question">
    <label for={`answer-${of}-${i}`}>{item.question}</label>
    {#if item.options.length > 0}
      <div class="options" role="radiogroup" aria-label={t('chat.options')}>
        {#each item.options as option, j (j)}
          <label class="option">
            <input type="radio" name={`options-${of}-${i}`} value={option} checked={answers[i] === option} onchange={() => (answers[i] = option)} />
            {option}
          </label>
        {/each}
      </div>
    {/if}
    <input id={`answer-${of}-${i}`} type="text" bind:value={answers[i]} placeholder={item.default} maxlength={item.planned ? TEXT_MAX : undefined} {onkeydown} />
    <span class="proposed">{t('chat.proposed', { answer: item.default })}</span>
  </div>
{/each}

<style>
  .question {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .question > label {
    overflow-wrap: anywhere;
  }
  input[type='text'] {
    font: inherit;
    color: inherit;
    background: var(--card);
    border: 1px solid var(--input-border);
    border-radius: 6px;
    padding: 4px 8px;
  }
  .options {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .option {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px 2px 4px;
    border: 1px solid var(--card-line);
    border-radius: 6px;
    font-size: 12px;
  }
  .proposed {
    font-size: 12px;
    color: var(--muted);
  }
</style>
