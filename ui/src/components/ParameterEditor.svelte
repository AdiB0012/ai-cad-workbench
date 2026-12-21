<script lang="ts">
  // One parameter, edited by hand (F-107; spec section 7, key interaction 4).
  // The expression field sends set_parameter when it changes. A parameter
  // that is a plain number gets a slider: dragging previews each value
  // through the core, only the newest one at a time, and releasing commits
  // it once as one undo step (architecture, "Live edits"). The UI keeps no
  // copy of the value: the change comes back as a patch.
  import { getContext } from 'svelte';
  import type { EditResult, ParameterView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { Coalescer } from '../lib/edit/coalesce';
  import { expressionAt, literal, sliderRange } from '../lib/edit/slider';
  import { t } from '../lib/i18n/index.svelte';
  import EditResultLine from './EditResultLine.svelte';

  let { parameter }: { parameter: ParameterView } = $props();
  const core = getContext<CoreState>('core');

  const number = $derived(parameter.error === null ? literal(parameter.expression) : null);
  const range = $derived(number ? sliderRange(number.value, number.unit) : null);
  /** The slider's position while a drag is under way. */
  let dragging = $state<number | null>(null);
  /** Counts the slider's moves, so a commit ends only the drag it came from. */
  let moves = 0;
  /** The expression the newest preview answered for, and its answer. */
  let shown = $state<{ expression: string; result: EditResult } | null>(null);
  /** The core's answer to the last edit, if it was made on this parameter. */
  const committed = $derived.by(() => {
    const answer = core.answer;
    const input = answer?.input as { name?: unknown } | undefined;
    return answer?.tool === 'set_parameter' && input?.name === parameter.name ? answer.result : null;
  });

  const live = new Coalescer<string>(async (expression) => {
    const result = await core.preview('set_parameter', { name: parameter.name, value: expression });
    // A preview that failed leaves no older answer behind for its value.
    if (dragging !== null) {
      shown = result ? { expression, result } : null;
    }
  });

  function positionText(value: number): string {
    return number && range ? expressionAt(value, number.unit, range.step) : String(value);
  }

  function oninput(event: Event): void {
    const value = Number((event.currentTarget as HTMLInputElement).value);
    moves += 1;
    dragging = value;
    live.push(positionText(value));
  }

  async function commit(expression: string): Promise<void> {
    const mine = moves;
    live.drop();
    const label = t('edit.setParameter', { name: parameter.name, value: expression });
    await core.edit('set_parameter', { name: parameter.name, value: expression }, label);
    // A newer move, such as a held arrow key, keeps its own drag going.
    if (moves === mine) {
      dragging = null;
      shown = null;
    }
  }

  function onrelease(event: Event): void {
    const value = Number((event.currentTarget as HTMLInputElement).value);
    void commit(positionText(value));
  }

  function onexpression(event: Event): void {
    const field = event.currentTarget as HTMLInputElement;
    const expression = field.value.trim();
    if (expression === '' || expression === parameter.expression) {
      field.value = parameter.expression;
      return;
    }
    void commit(expression);
  }
</script>

<div class="parameter" role="group" aria-label={parameter.name}>
  <div class="line">
    <span class="name">{parameter.name}</span>
    {#if dragging !== null}
      <span class="num next">{t('edit.preview', { value: positionText(dragging) })}</span>
    {:else}
      <span class="num value" class:error={parameter.error !== null} title={parameter.error ?? undefined}>
        {parameter.value ?? t('project.noValue')}
      </span>
    {/if}
  </div>
  <input
    class="expression"
    type="text"
    spellcheck="false"
    aria-label={t('parameter.expression', { name: parameter.name })}
    value={parameter.expression}
    onchange={onexpression}
  />
  {#if number && range}
    <input
      class="slider"
      type="range"
      min={range.min}
      max={range.max}
      step={range.step}
      value={dragging ?? number.value}
      aria-label={t('parameter.slider', { name: parameter.name })}
      aria-valuetext={positionText(dragging ?? number.value)}
      {oninput}
      onchange={onrelease}
    />
  {/if}
  {#if shown && dragging !== null}
    <!-- An answer for an older position than the slider's shows dimmed until the newest arrives. -->
    <div class:stale={shown.expression !== positionText(dragging)}><EditResultLine result={shown.result} /></div>
  {:else if committed && !committed.ok}
    <EditResultLine result={committed} />
  {/if}
</div>

<style>
  .parameter {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 4px 0;
  }
  .line {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }
  .name {
    flex: 1;
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  .num {
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .value.error {
    color: var(--bad);
  }
  .next {
    color: var(--accent);
  }
  .expression {
    font: inherit;
    font-size: 12px;
    padding: 2px 6px;
    border: 1px solid var(--card-line);
    border-radius: 6px;
    background: var(--card);
    color: inherit;
  }
  .stale {
    opacity: 0.6;
  }
  .slider {
    width: 100%;
    margin: 0;
    accent-color: var(--accent-fill);
  }
</style>
