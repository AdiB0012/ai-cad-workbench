<script lang="ts">
  // The form of one place of a part (F-111): what of the part goes on which
  // element of the skeleton or which interface, then an offset and a turn. A
  // face is picked in the view while the form is open. It sends `place_part`.
  import { getContext, untrack } from 'svelte';
  import { freePlace, INTERFACE, placeCall, placeFields, unplaced } from '../lib/assembly';
  import type { PlaceView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName, placeName } from '../lib/names.svelte';
  import ActionButton from './ActionButton.svelte';
  import LayoutCard from './LayoutCard.svelte';
  import TripleField from './TripleField.svelte';

  let { place, part, face }: { place: PlaceView | null; part: string | null; face: string | null } = $props();

  const core = getContext<CoreState>('core');
  const first = untrack(() => place?.part ?? part ?? unplaced(core.parts, core.places)[0]?.id ?? core.parts[0]?.id ?? '');
  // The card is made for one place with these values: the panel makes
  // another card for another one, and when the values change.
  const start = untrack(() => placeFields(place, first, place?.place ?? freePlace(first, core.places), face, core.skeleton[0]?.name ?? ''));
  let fields = $state(untrack(() => ({ ...start, offset: [...start.offset], turn: [...start.turn] })));
  const input = $derived(placeCall(fields));
  const name = $derived(fields.place.trim());
  /** The user typed a name for the place, so another part does not change it. */
  let named = $state(false);

  function ofPart(id: string): void {
    fields.part = id;
    fields.face = '';
    if (!named) fields.place = freePlace(id, core.places);
  }

  // While a face holds the part, a click on one of its faces picks that
  // one. A face the place has already gives way to a new click only.
  const before = untrack(() => core.selectedRefs);
  $effect(() => {
    const selection = core.selectedRefs;
    if (fields.held !== 'face' || (selection === before && start.face !== '')) return;
    const picked = selection.filter((s) => s.part === fields.part && s.kind === 'face').at(-1)?.reference;
    if (picked && 'face' in picked) fields.face = picked.face;
  });
</script>

<LayoutCard
  title={place ? placeName(place.place, place.part) : t('layout.newPlace')}
  tool="place_part"
  {input}
  was={place && placeCall(start)}
  taken={!place && core.places.some((p) => p.place === name) ? name : null}
  label={t(place ? 'edit.setPlace' : 'edit.addPlace', { place: placeName(name, fields.part) })}
  remove={place && {
    input: { part: place.part, place: place.place },
    label: t('edit.removePlace', { place: placeName(place.place, place.part) }),
    text: 'layout.takeOut',
  }}
>
  {#if !place}
    <div class="field">
      <label for="layout-part">{t('layout.part')}</label>
      <select id="layout-part" value={fields.part} onchange={(event) => ofPart(event.currentTarget.value)}>
        {#each core.parts as { id } (id)}<option value={id}>{partName(id)}</option>{/each}
      </select>
    </div>
    <div class="field">
      <label for="layout-place">{t('layout.placeName')}</label>
      <input
        id="layout-place"
        type="text"
        spellcheck="false"
        autocomplete="off"
        bind:value={fields.place}
        oninput={() => (named = true)}
      />
    </div>
  {:else if place.part !== place.place}
    <div class="field"><span>{t('layout.part')}</span><span>{partName(place.part)}</span></div>
  {/if}
  {#if core.skeleton.length === 0}
    <p class="hint">{t('layout.noSkeleton')}</p>
    <ActionButton id="layout.addElement" variant="text" tone="secondary">{t('layout.addElementText')}</ActionButton>
  {:else}
    <div class="field">
      <label for="layout-on">{t('layout.on')}</label>
      <select id="layout-on" bind:value={fields.on}>
        {#each core.skeleton as { name } (name)}<option value={name}>{name}</option>{/each}
        {#if core.interfaces.length > 0}
          <optgroup label={t('layout.interfaces')}>
            {#each core.interfaces as { name } (name)}<option value={INTERFACE + name}>{name}</option>{/each}
          </optgroup>
        {/if}
      </select>
    </div>
    <div class="field">
      <label for="layout-held">{t('layout.held')}</label>
      <select id="layout-held" bind:value={fields.held}>
        <option value="origin">{t('layout.heldOrigin')}</option>
        {#each ['X', 'Y', 'Z'] as axis (axis)}<option value={axis}>{t('layout.heldAxis', { axis })}</option>{/each}
        <option value="face">{t('layout.heldFace')}</option>
      </select>
      {#if fields.held === 'face'}
        <p class="hint face">
          {#if fields.face !== ''}<b data-face>{fields.face}</b>{/if}
          {t('layout.pickFace', { part: partName(fields.part) })}
        </p>
      {/if}
    </div>
    {#if fields.held !== 'origin'}
      <div class="field">
        <label for="layout-flip">{t('layout.flip')}</label>
        <input id="layout-flip" type="checkbox" bind:checked={fields.flip} />
      </div>
    {/if}
    <TripleField name={t('layout.offset')} unit="mm" bind:values={fields.offset} />
    <TripleField name={t('layout.turn')} unit="°" bind:values={fields.turn} />
    <div class="field">
      <label for="layout-why">{t('layout.why')}</label>
      <input id="layout-why" type="text" autocomplete="off" placeholder={place?.intent?.text ?? t('form.optional')} bind:value={fields.intent} />
    </div>
  {/if}
</LayoutCard>

<style>
  .face b {
    display: block;
    font-size: 12px;
    font-weight: 500;
    color: var(--text);
    overflow-wrap: anywhere;
  }
</style>
