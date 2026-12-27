<script lang="ts">
  // The form of one element of the skeleton (F-117): a plane, an axis, a
  // point or a space, with values or expressions. It sends `set_skeleton`.
  import { getContext, untrack } from 'svelte';
  import { elementCall, elementFields } from '../lib/assembly';
  import type { ElementView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import LayoutCard from './LayoutCard.svelte';
  import TripleField from './TripleField.svelte';

  let { element }: { element: ElementView | null } = $props();

  // The card is made for one element with these values: the panel makes
  // another card for another one, and when the values change.
  const start = untrack(() => elementFields(element));
  let fields = $state(untrack(() => elementFields(element)));
  const input = $derived(elementCall(fields));
  const name = $derived(fields.name.trim());
  const core = getContext<CoreState>('core');
</script>

<LayoutCard
  title={element?.name ?? t('layout.newElement')}
  tool="set_skeleton"
  {input}
  was={element && elementCall(start)}
  taken={!element && core.skeleton.some((e) => e.name === name) ? name : null}
  label={t(element ? 'edit.setElement' : 'edit.addElement', { name })}
  remove={element && { input: { name: element.name }, label: t('edit.removeElement', { name }), text: 'layout.remove' }}
>
  {#if !element}
    <div class="field">
      <label for="layout-name">{t('layout.name')}</label>
      <input id="layout-name" type="text" spellcheck="false" autocomplete="off" placeholder="front_axle" bind:value={fields.name} />
    </div>
  {/if}
  <div class="field">
    <label for="layout-kind">{t('layout.kindOf')}</label>
    <select id="layout-kind" bind:value={fields.kind}>
      <option value="axis">{t('layout.axis')}</option>
      <option value="plane">{t('layout.plane')}</option>
      <option value="point">{t('layout.point')}</option>
      <option value="space">{t('layout.space')}</option>
    </select>
  </div>
  {#if fields.kind === 'plane'}
    <div class="field">
      <label for="layout-plane">{t('layout.along')}</label>
      <select id="layout-plane" bind:value={fields.plane}>
        {#each ['XY', 'XZ', 'YZ'] as plane (plane)}<option value={plane}>{plane}</option>{/each}
      </select>
    </div>
    <div class="field">
      <label for="layout-offset">{t('layout.offset')}</label>
      <input
        id="layout-offset"
        type="text"
        spellcheck="false"
        autocomplete="off"
        title={t('layout.quantityTitle', { unit: 'mm' })}
        bind:value={fields.offset}
      />
    </div>
  {:else if fields.kind === 'space'}
    <!-- The room inside the body for a component (F-407). -->
    <TripleField name={t('layout.from')} unit="mm" bind:values={fields.from} />
    <TripleField name={t('layout.to')} unit="mm" bind:values={fields.to} />
  {:else}
    {#if fields.kind === 'axis'}
      <div class="field">
        <label for="layout-axis">{t('layout.along')}</label>
        <select id="layout-axis" bind:value={fields.axis}>
          {#each ['X', 'Y', 'Z'] as axis (axis)}<option value={axis}>{axis}</option>{/each}
        </select>
      </div>
    {/if}
    <TripleField name={t(fields.kind === 'axis' ? 'layout.through' : 'layout.at')} unit="mm" bind:values={fields.at} />
  {/if}
  <div class="field">
    <label for="layout-why">{t('layout.why')}</label>
    <input id="layout-why" type="text" autocomplete="off" placeholder={element?.intent?.text ?? t('form.optional')} bind:value={fields.intent} />
  </div>
</LayoutCard>
