<script lang="ts">
  // The project's scale (F-103), the same for everything in it. A new one
  // lists each size it changes before Apply, and is one undo step. A length
  // somebody typed follows it only once it is ticked here. The core says
  // which can: a wall, a hole and what they hang on are not in the list. It
  // works out every size too (AD-04).
  // The vehicle's own measures are ticked from the start, so that the car
  // keeps its proportions. Not in a project that is as large as the real
  // thing: there the sizes are often those of the model already, and they
  // would shrink a second time.
  import { getContext, onMount, untrack } from 'svelte';
  import type { EditResult, ParameterView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { mm } from '../lib/collisions';
  import { t } from '../lib/i18n/index.svelte';
  import { asText, scaleIn } from '../lib/menu/imports';
  import LayoutCard from './LayoutCard.svelte';

  const core = getContext<CoreState>('core');

  const now = $derived(core.imports.one_to);
  let text = $state(untrack(() => asText(now)));
  const one_to = $derived(scaleIn(text));

  const proposed = $derived(core.parameters.filter((p) => p.to_scale === 'proposed'));
  const others = $derived(core.parameters.filter((p) => p.to_scale === 'can'));
  /** What the user ticked or unticked. The rest is as it was proposed. */
  let picked = $state.raw<Record<string, boolean>>({});
  const follows = ({ name, to_scale }: ParameterView) => picked[name] ?? (to_scale === 'proposed' && now !== 1);
  const follow = $derived([...proposed, ...others].filter(follows).map((p) => p.name));
  /** Until something is typed or ticked, the form changes nothing. */
  const touched = $derived(one_to !== now || Object.keys(picked).length > 0);
  const input = $derived(one_to === null || !touched ? null : { one_to, ...(follow.length > 0 && { follow }) });

  /** The sizes the change alters, as `set_scale` lists them (Appendix A, 2.37). */
  interface Changed {
    name: string;
    was: number;
    now: number;
    unit: string;
  }
  const changes = ({ measure }: EditResult): Changed[] => (Array.isArray(measure.parameters) ? (measure.parameters as Changed[]) : []);

  // The button in the header opens the form wherever the panel stands, and
  // what the scale changes is a long list: it starts at the top of the panel.
  let first = $state<HTMLElement>();
  onMount(() => {
    const card = first?.closest('.card');
    const panel = card?.closest('.content');
    if (card && panel && card.getBoundingClientRect().bottom > panel.getBoundingClientRect().bottom) card.scrollIntoView();
  });
</script>

{#snippet tick(parameter: ParameterView)}
  <label>
    <input
      type="checkbox"
      checked={follows(parameter)}
      onchange={(event) => (picked = { ...picked, [parameter.name]: event.currentTarget.checked })}
    />
    <span class="name">{parameter.name}</span>
    <span class="num">{parameter.value}</span>
  </label>
{/snippet}

<LayoutCard title={t('scale.action')} tool="set_scale" {input} was={{ one_to: now }} label={t('edit.scale', { one_to: text.trim() })}>
  <div class="field" bind:this={first}>
    <label for="scale-to">{t('import.scale')}</label>
    <span class="to">1 : <input id="scale-to" type="text" inputmode="decimal" spellcheck="false" autocomplete="off" bind:value={text} /></span>
    {#if one_to === null && text.trim() !== ''}<p class="hint" role="status">{t('reference.scaleWrong')}</p>{/if}
  </div>
  {#if proposed.length + others.length > 0}
    <fieldset>
      <legend>{t('scale.follow')}</legend>
      {#each proposed as parameter (parameter.name)}{@render tick(parameter)}{/each}
      {#if others.length > 0}
        <details open={proposed.length === 0 && others.length < 6}>
          <summary>{t('scale.others', { count: others.length })}</summary>
          {#each others as parameter (parameter.name)}{@render tick(parameter)}{/each}
        </details>
      {/if}
    </fieldset>
  {/if}
  <p class="note">{t('scale.kept')}</p>
  {#snippet answered(result)}
    {@const sizes = changes(result)}
    {#if sizes.length > 0}
      <p class="caption" id="scale-changes">{t('scale.changes', { was: asText(now), now: asText(one_to ?? now) })}</p>
      <ul aria-labelledby="scale-changes">
        {#each sizes as { name, was, now: next, unit } (name)}
          <li>
            <span class="name">{name}</span>
            <span class="num">{t('change.from', { was: mm(was), now: unit === '1' ? mm(next) : `${mm(next)} ${unit}` })}</span>
          </li>
        {/each}
      </ul>
    {:else if one_to !== now}
      <p class="note">{t('scale.none')}</p>
    {/if}
    {#if one_to !== now && (Number(result.measure.import_count) > 0 || Number(result.measure.blueprint_count) > 0)}
      <p class="note">{t('scale.brought')}</p>
    {/if}
  {/snippet}
</LayoutCard>

<style>
  .to {
    display: flex;
    align-items: center;
    gap: 6px;
    white-space: nowrap;
  }
  .to input {
    max-width: 80px;
  }
  fieldset {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 0;
    padding: 0;
    border: 0;
  }
  legend,
  summary,
  .caption {
    margin: 0;
    padding: 0 0 2px;
    font-size: 12px;
    color: var(--muted);
  }
  summary {
    cursor: pointer;
  }
  fieldset label {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 24px;
    font-size: 12px;
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  label .num {
    color: var(--muted);
  }
  .note {
    margin: 0;
    font-size: 11px;
    color: var(--muted);
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
    font-size: 12px;
  }
  /* A long name stands above its sizes, so neither is cut in a narrow panel. */
  li {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    column-gap: 8px;
    padding: 2px 0;
    border-top: 1px solid var(--divider);
  }
  li .name {
    flex: 0 1 auto;
  }
  li .num {
    margin-left: auto;
    white-space: nowrap;
  }
</style>
