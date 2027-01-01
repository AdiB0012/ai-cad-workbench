<script lang="ts">
  // The form of one place of a part (F-111): what of the part goes on which
  // element of the skeleton or which interface, then an offset and a turn. A
  // face is picked in the view while the form is open. A new place can also
  // take a component of the library, which then stands there by itself, to
  // build around (F-404). The place of a mirrored part follows that of its
  // original until the user picks something else for it. It sends `place_part`.
  import { getContext, untrack } from 'svelte';
  import { freeName, freePlace, INTERFACE, mirroredName, placeCall, placeFields, shown, unplaced } from '../lib/assembly';
  import type { PlaceView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { byCategory, categoryOf, nameOf } from '../lib/component-list';
  import { rangeOf, rangeText } from '../lib/component-text';
  import { t } from '../lib/i18n/index.svelte';
  import { partName, placeName, readable } from '../lib/names.svelte';
  import { wholeParts } from '../lib/pieces';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import LayoutCard from './LayoutCard.svelte';
  import TripleField from './TripleField.svelte';

  let {
    place,
    part,
    face,
    component = null,
  }: {
    place: PlaceView | null;
    part: string | null;
    face: string | null;
    /** The component of the library that the user chose to build around. */
    component?: string | null;
  } = $props();

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');
  /** What a new place can take from the library. */
  const library = $derived(byCategory(core.components.components.filter((c) => c.spec !== null), ''));
  /** The component a part is, which stands in the project by itself. */
  const held = (id: string) => core.parts.find((p) => p.id === id && p.bought)?.features[0];
  const nameFor = (id: string): string => {
    const from = core.components.components.find((c) => c.id === id);
    return from ? freeName(categoryOf(from), core.parts, core.places) : '';
  };
  /** The parts that can stand somewhere: a piece stands where the part it belongs to does (F-803). */
  const standing = $derived(wholeParts(core.parts));
  const first = untrack(() => place?.part ?? part ?? unplaced(core.parts, core.places)[0]?.id ?? standing[0]?.id ?? '');
  // The card is made for one place with these values: the panel makes
  // another card for another one, and when the values change.
  const start = untrack(() => {
    const fields = placeFields(place, first, place?.place ?? (first === '' ? '' : freePlace(first, core.places)), face, core.skeleton[0]?.name ?? '');
    if (component !== null) return { ...fields, part: '', component, place: nameFor(component) };
    const own = held(fields.part);
    const length = own?.inputs.length_mm;
    return { ...fields, stands: String(own?.inputs.component ?? ''), length: length === undefined ? '' : shown(length) };
  });
  let fields = $state(untrack(() => ({ ...start, offset: [...start.offset], turn: [...start.turn] })));
  /** How long the component there can be, when its place decides (F-404). */
  const range = $derived(rangeOf(core.components.components.find((c) => c.id === (fields.component || fields.stands))?.spec));
  // An emptied field gives a shock that stands there its whole length back.
  const length = $derived(range === null ? '' : fields.length.trim() === '' && start.length !== '' && fields.part === start.part ? String(range[1]) : fields.length);
  const input = $derived(placeCall({ ...fields, length }));
  const name = $derived(fields.place.trim());
  /** What the place mirrors, until the user picks something for the part to stand on by itself (F-111). */
  const mirrors = $derived(fields.on === '' ? place?.mirrors : undefined);
  /** The user typed a name for the place, so another part does not change it. */
  let named = $state(false);

  /** A component stands as it comes, by its origin or an axis: it has no face that a rebuild made. */
  const isBought = $derived(fields.component !== '' || core.parts.some((p) => p.id === fields.part && p.bought));

  /** What the list calls a component, so none is taken for a part. */
  const COMPONENT = 'component:';

  function take(what: string): void {
    const bought = what.startsWith(COMPONENT);
    fields.component = bought ? what.slice(COMPONENT.length) : '';
    fields.part = bought ? '' : what;
    fields.stands = String(held(fields.part)?.inputs.component ?? '');
    fields.length = '';
    fields.face = '';
    if (!named) fields.place = bought ? nameFor(fields.component) : freePlace(what, core.places);
    if (isBought && fields.held === 'face') fields.held = 'origin';
    // The way to a first element and back keeps what was picked.
    const form = view.layoutForm;
    if (form?.kind === 'place') Object.assign(form, { part: fields.part || null, component: fields.component || null });
  }

  // The view keeps what the place stands on in sight, also with the guides off (F-117).
  $effect(() => {
    const { on } = fields;
    untrack(() => {
      if (view.layoutForm?.kind === 'place') view.layoutForm.on = on;
    });
  });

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
  taken={!place && (core.places.some((p) => p.place === name) || (fields.component !== '' && core.parts.some((p) => p.id === name))) ? name : null}
  label={t(place ? 'edit.setPlace' : 'edit.addPlace', { place: fields.component === '' ? placeName(name, fields.part) : readable(name) })}
  remove={place && {
    input: { part: place.part, place: place.place },
    label: t('edit.removePlace', { place: placeName(place.place, place.part) }),
    text: 'layout.takeOut',
  }}
>
  {#if !place}
    <div class="field">
      <label for="layout-part">{t('layout.part')}</label>
      <select
        id="layout-part"
        value={fields.component === '' ? fields.part : COMPONENT + fields.component}
        onchange={(event) => take(event.currentTarget.value)}
      >
        {#if first === ''}<option value="" disabled>{t('layout.pickPart')}</option>{/if}
        {#each standing as { id } (id)}<option value={id}>{partName(id)}</option>{/each}
        {#each library as { category, members } (category)}
          <optgroup label={t('layout.fromLibrary', { category: t(`components.category.${category}`) })}>
            {#each members as c (c.id)}<option value={COMPONENT + c.id}>{nameOf(c)}</option>{/each}
          </optgroup>
        {/each}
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
  {#if core.skeleton.length === 0 && !mirrors}
    <p class="hint">{t('layout.noSkeleton')}</p>
    <ActionButton id="layout.addElement" variant="text" tone="secondary">{t('layout.addElementText')}</ActionButton>
  {:else}
    <div class="field">
      <label for="layout-on">{t('layout.on')}</label>
      <select id="layout-on" bind:value={fields.on}>
        {#if place?.mirrors}<option value="">{t('layout.mirrorOf', { place: mirroredName(place.mirrors.mirrored, core.places) })}</option>{/if}
        {#each core.skeleton as { name } (name)}<option value={name}>{name}</option>{/each}
        {#if core.interfaces.length > 0}
          <optgroup label={t('layout.interfaces')}>
            {#each core.interfaces as { name } (name)}<option value={INTERFACE + name}>{name}</option>{/each}
          </optgroup>
        {/if}
      </select>
    </div>
    {#if mirrors}
      <p class="hint">{t('layout.mirrorHint', { place: mirroredName(mirrors.mirrored, core.places) })}</p>
    {:else}
      <div class="field">
        <label for="layout-held">{t('layout.held')}</label>
        <select id="layout-held" bind:value={fields.held}>
          <option value="origin">{t(isBought ? 'layout.heldMount' : 'layout.heldOrigin')}</option>
          {#each ['X', 'Y', 'Z'] as axis (axis)}<option value={axis}>{t('layout.heldAxis', { axis })}</option>{/each}
          {#if !isBought}<option value="face">{t('layout.heldFace')}</option>{/if}
        </select>
        {#if fields.held === 'face'}
          <p class="hint face">
            {#if fields.face !== ''}<b data-face>{fields.face}</b>{/if}
            {t('layout.pickFace', { part: partName(fields.part) })}
          </p>
        {/if}
      </div>
      {#if range}
        <div class="field">
          <label for="layout-length">{t('field.length_mm')}</label>
          <input
            id="layout-length"
            type="text"
            spellcheck="false"
            autocomplete="off"
            aria-describedby="layout-length-hint"
            title={t('layout.quantityTitle', { unit: 'mm' })}
            bind:value={fields.length}
          />
          <p class="hint" id="layout-length-hint">{rangeText(range)}</p>
        </div>
      {/if}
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
