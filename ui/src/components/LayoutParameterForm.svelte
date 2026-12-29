<script lang="ts">
  // The form of a parameter the layout hangs on, such as the wheelbase
  // (F-102, F-119). It lists the parts a new value moves before Apply. It
  // sends `set_parameter`, as the parameter's own field below does. One that
  // follows the project's scale is typed as large as the real thing, and the
  // core works out its size in the model (F-103).
  import { getContext, untrack } from 'svelte';
  import type { ParameterView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { canFollow, realSize, scaled, untied } from '../lib/edit/full-size';
  import { typedValue } from '../lib/edit/parameters';
  import { t } from '../lib/i18n/index.svelte';
  import LayoutCard from './LayoutCard.svelte';

  let { parameter }: { parameter: ParameterView } = $props();
  const core = getContext<CoreState>('core');

  // Another value of the parameter makes another card.
  const real = untrack(() => realSize(parameter));
  let value = $state(untrack(() => real ?? parameter.expression));
  /** Whether the field holds the size of the real thing. */
  let follows = $state(real !== null);
  /** What the typed text stands for: a number without a unit is in the parameter's own. */
  const typed = $derived(follows ? scaled(typedValue(value, parameter.value)) : typedValue(value, parameter.value));
  const call = (expression: string) => (expression === '' ? null : { name: parameter.name, value: expression });

  /** The field then holds the same size the other way. What was typed goes. */
  function tie(): void {
    if (follows) value = real ?? parameter.full_size ?? '';
    else value = real === null ? parameter.expression : untied(real, core.imports.one_to);
  }
</script>

<LayoutCard
  title={parameter.name}
  tool="set_parameter"
  input={call(typed)}
  was={call(parameter.expression)}
  label={t('edit.setParameter', { name: parameter.name, value: typed })}
>
  <div class="field">
    <label for="layout-value">{t(follows ? 'layout.realSize' : 'layout.value')}</label>
    <input id="layout-value" type="text" spellcheck="false" autocomplete="off" bind:value />
    {#if parameter.to_scale === 'follows' && parameter.full_size}
      <p class="hint">{follows ? t('scale.model', { size: parameter.value ?? '' }) : t('scale.real', { size: parameter.full_size })}</p>
    {/if}
  </div>
  {#if canFollow(parameter, core.imports.one_to)}
    <div class="field">
      <label for="layout-follows">{t('scale.follows')}</label>
      <input id="layout-follows" type="checkbox" bind:checked={follows} onchange={tie} />
    </div>
  {/if}
</LayoutCard>
