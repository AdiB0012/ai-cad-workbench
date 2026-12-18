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
  const range = $derived(number ? sliderRange(number.value) : null);
  /** The slider's position while a drag is under way. */
  let dragging = $state<number | null>(null);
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
    if (result && dragging !== null) {
      shown = { expression, result };
    }
  });

  function positionText(value: number): string {
    return number && range ? expressionAt(value, number.unit, range.step) : String(value);
  }

  function oninput(event: Event): void {
    const value = Number((event.currentTarget as HTMLInputElement).value);
    dragging = value;
    live.push(positionText(value));
  }

  async function commit(expression: string): Promise<void> {
    live.drop();
    const label = t('edit.setParameter', { name: parameter.name, value: expression });
    await core.edit('set_parameter', { name: parameter.name, value: expression }, label);
    dragging = null;
    shown = null;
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
    <EditResultLine result={shown.result} />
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
    padding: 2px 4px;
    border: 1px solid var(--divider);
    border-radius: 4px;
    background: transparent;
    color: inherit;
  }
  .slider {
    width: 100%;
    margin: 0;
    accent-color: var(--accent);
  }
</style>
