<script lang="ts">
  // Assemble mode's part of the project panel, above the project tree
  // (F-111, F-117; spec section 7): the skeleton with the parameters it
  // hangs on, and where each part stands. A click on a row opens its form
  // below it; something new has its form at the top of its section. What an
  // undo or a build changes under an open form starts that form again, so
  // Apply never writes the old values back.
  import { getContext } from 'svelte';
  import { elementKind, layoutParameters, unplaced } from '../lib/assembly';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName, placeName } from '../lib/names.svelte';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import ElementForm from './ElementForm.svelte';
  import Icon from './Icon.svelte';
  import LayoutParameterForm from './LayoutParameterForm.svelte';
  import PlaceForm from './PlaceForm.svelte';

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const form = $derived(view.layoutForm);
  const parameters = $derived(layoutParameters(core.parameters, core.skeleton, core.places));
  const nowhere = $derived(unplaced(core.parts, core.places));
  /** The sections the user folded away. A form that opens in one shows it again. */
  let folded = $state({ skeleton: false, places: false });
  const open = $derived({
    skeleton: !folded.skeleton || form?.kind === 'element' || form?.kind === 'parameter',
    places: !folded.places || form?.kind === 'place',
  });
</script>

{#snippet head(section: 'skeleton' | 'places', count: number)}
  <h3>
    <button
      type="button"
      aria-expanded={open[section]}
      aria-controls={`layout-${section}`}
      title={t(`layout.${section}Title`)}
      onclick={() => {
        folded[section] = open[section];
        if (folded[section] && form && (form.kind === 'place') === (section === 'places')) view.layoutForm = null;
      }}
    >
      <Icon name={open[section] ? 'chevronDown' : 'chevronRight'} size={12} />
      <span class="title">{t(`layout.${section}`)}</span>
      <span class="count num">{count}</span>
    </button>
  </h3>
{/snippet}

{#if core.project}
  <div class="layout">
    <section aria-label={t('layout.skeleton')}>
      {@render head('skeleton', parameters.length + core.skeleton.length)}
      {#if open.skeleton}
        <div id="layout-skeleton">
          {#if form?.kind === 'element' && form.name === null}<ElementForm element={null} />{/if}
          {#if core.skeleton.length === 0}<p class="empty">{t('layout.noSkeleton')}</p>{/if}
          <ul>
            {#each parameters as parameter (parameter.name)}
              <li data-layout-parameter={parameter.name}>
                <ActionButton id={`layout.parameter.${parameter.name}`} variant="text">
                  <span class="name">{parameter.name}</span>
                  <span class="value num" class:bad={parameter.error !== null}>{parameter.value ?? t('project.noValue')}</span>
                </ActionButton>
                {#if form?.kind === 'parameter' && form.name === parameter.name}
                  {#key parameter.expression}<LayoutParameterForm {parameter} />{/key}
                {/if}
              </li>
            {/each}
            {#each core.skeleton as element (element.name)}
              <li data-element={element.name}>
                <ActionButton id={`layout.element.${element.name}`} variant="text">
                  <span class="name">{element.name}</span>
                  <span class="value">{elementKind(element, t)}</span>
                </ActionButton>
                {#if element.error}<p class="why">{element.error}</p>{/if}
                {#if form?.kind === 'element' && form.name === element.name}
                  {#key JSON.stringify(element.input)}<ElementForm {element} />{/key}
                {/if}
              </li>
            {/each}
          </ul>
          <span class="add"><ActionButton id="layout.addElement" variant="text">{t('layout.addElementText')}</ActionButton></span>
        </div>
      {/if}
    </section>
    <section aria-label={t('layout.places')}>
      {@render head('places', core.places.length)}
      {#if open.places}
        <div id="layout-places">
          {#if form?.kind === 'place' && form.place === null}
            {#key form}<PlaceForm place={null} part={form.part} face={form.face} />{/key}
          {/if}
          {#if core.parts.length === 0}<p class="empty">{t('layout.noParts')}</p>{/if}
          <ul>
            {#each core.places as place (place.place)}
              {@const element = String((place.input.on as { skeleton?: string } | undefined)?.skeleton)}
              <li data-place={place.place} class:away={view.hidden.has(place.part)}>
                <ActionButton id={`layout.place.${place.place}`} variant="text">
                  <span class="name">{placeName(place.place, place.part)}</span>
                  <span class="value">
                    {place.waits
                      ? t('layout.waits')
                      : place.part === place.place
                        ? t('layout.placeOn', { element })
                        : t('layout.placeOf', { part: partName(place.part), element })}
                  </span>
                </ActionButton>
                {#if place.error}<p class="why">{place.error.detail}</p>{/if}
                {#if form?.kind === 'place' && form.place === place.place}
                  {#key JSON.stringify(place.input)}<PlaceForm {place} part={place.part} face={null} />{/key}
                {/if}
              </li>
            {/each}
            {#each nowhere as part (part.id)}
              <li data-unplaced={part.id} class:away={view.hidden.has(part.id)}>
                <ActionButton id={`layout.part.${part.id}`} variant="text">
                  <span class="name">{partName(part.id)}</span>
                  <span class="value none">{t('layout.notPlaced')}</span>
                </ActionButton>
              </li>
            {/each}
          </ul>
          {#if core.parts.length > 0}
            <span class="add"><ActionButton id="layout.addPlace" variant="text">{t('layout.addPlaceText')}</ActionButton></span>
          {/if}
        </div>
      {/if}
    </section>
  </div>
{/if}

<style>
  .layout {
    display: flex;
    flex-direction: column;
    gap: 14px;
    margin-bottom: 14px;
  }
  h3 {
    margin: 0 0 2px;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  h3 button {
    display: flex;
    align-items: center;
    gap: 5px;
    width: 100%;
    padding: 2px 0;
    border: 0;
    background: none;
    font: inherit;
    color: inherit;
    text-align: left;
  }
  .title {
    flex: 1;
  }
  .count {
    font-weight: 400;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  /* As the mockups draw a row: its name, and what it is at the right. */
  li > :global(.tb) {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    width: calc(100% + 12px);
    min-height: 28px;
    margin: 0 -6px;
    padding: 3px 6px;
    text-align: left;
  }
  li > :global(.tb[aria-pressed='true']) {
    background: var(--accent-soft);
  }
  .name {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .value {
    flex: none;
    max-width: 65%;
    font-size: 12px;
    color: var(--muted);
    text-align: right;
    overflow-wrap: anywhere;
  }
  .value.none {
    font-style: italic;
  }
  .value.bad,
  .why {
    color: var(--bad);
  }
  .why {
    margin: 0 0 4px;
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .away .name {
    color: var(--muted);
  }
  .empty {
    margin: 0 0 4px;
    color: var(--muted);
  }
  .add :global(.tb) {
    margin-left: -6px;
    padding: 4px 6px;
    text-align: left;
    color: var(--accent);
  }
</style>
