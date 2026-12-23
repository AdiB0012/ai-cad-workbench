<script lang="ts">
  // The form of a parameter the layout hangs on, such as the wheelbase
  // (F-102, F-119). It lists the parts a new value moves before Apply. It
  // sends `set_parameter`, as the parameter's own field below does.
  import { untrack } from 'svelte';
  import type { ParameterView } from '../lib/core';
  import { t } from '../lib/i18n/index.svelte';
  import LayoutCard from './LayoutCard.svelte';

  let { parameter }: { parameter: ParameterView } = $props();

  // Another value of the parameter makes another card.
  let value = $state(untrack(() => parameter.expression));
  const call = (expression: string) => (expression.trim() === '' ? null : { name: parameter.name, value: expression.trim() });
</script>

<LayoutCard
  title={parameter.name}
  tool="set_parameter"
  input={call(value)}
  was={call(parameter.expression)}
  label={t('edit.setParameter', { name: parameter.name, value: value.trim() })}
>
  <div class="field">
    <label for="layout-value">{t('layout.value')}</label>
    <input id="layout-value" type="text" spellcheck="false" autocomplete="off" bind:value />
  </div>
</LayoutCard>
