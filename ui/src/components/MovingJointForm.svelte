<script lang="ts">
  // The form of one moving joint (F-111): which part moves, on what it hangs,
  // how it moves, about what or along what, and how far. Where the joint is
  // comes from a name, never from typed coordinates (F-119): an axis or a face
  // of the part, the skeleton or an interface. The part it hangs on can name
  // the same spot in its own words, and the joint brings the two together. A
  // face is picked in the view while the form is open. It sends
  // `set_moving_joint`.
  import { getContext, untrack } from 'svelte';
  import type { MotionKind, JointView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { anchorName, anchorOf, anchorsFor, calledAt, FACE, freeJoint, MOTION_KINDS, jointCall, jointFields, looseEnd } from '../lib/moving';
  import { partName } from '../lib/names.svelte';
  import type { View } from '../lib/view.svelte';
  import LayoutCard from './LayoutCard.svelte';

  let { joint }: { joint: JointView | null } = $props();

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');
  const placeOf = (name: string) => core.places.find((p) => p.place === name);
  const best = (kind: MotionKind, place: string) => anchorOf(kind, placeOf(place), core.skeleton, core.interfaces);
  // The card is made for one joint with these values: the panel makes
  // another card for another one, and when the values change.
  const start = untrack(() => {
    // The part the user pointed at last, unless a joint moves it already.
    const picked = core.selectedRefs.length > 0 ? view.pickedPlace : null;
    const free = picked !== null && placeOf(picked) && !core.joints.some(({ moves }) => moves === picked);
    const moves = free ? picked : looseEnd(core.places, core.joints);
    return jointFields(joint, moves, best('revolute', moves), freeJoint(moves, core.joints));
  });
  let fields = $state(untrack(() => ({ ...start, turn: [...start.turn], slide: [...start.slide] })));
  const input = $derived(jointCall(fields));
  const name = $derived(fields.name.trim());
  /** The user typed a name for the joint, so another part does not change it. */
  let named = $state(false);
  /** The part of each side of the joint; the project itself is none. */
  const part = $derived(placeOf(fields.moves)?.part ?? fields.moves);
  const onPart = $derived(fields.on === '' ? null : (placeOf(fields.on)?.part ?? fields.on));
  /** A component stands as it comes: it has no face that a rebuild made. */
  const isBought = (id: string) => core.parts.some((p) => p.id === id && p.bought);

  /** Another part: its joint is at what it stands on, and has its name. */
  function take(moves: string): void {
    fields.moves = moves;
    fields.face = '';
    if (fields.on === moves) hang('');
    if (!joint && !named) fields.name = freeJoint(moves, core.joints);
    fields.at = best(fields.kind, moves);
  }

  /** Another part to hang on: a spot on the one before is none on this one. */
  function hang(on: string): void {
    fields.on = on;
    fields.onFace = '';
    if (fields.onAt === FACE || fields.onAt.startsWith('axis.')) fields.onAt = '';
  }

  /** Another way to move: where the joint is stays, if it can be there. */
  function act(kind: MotionKind): void {
    fields.kind = kind;
    const lost = (at: string, other: boolean) => {
      const { skeleton, interfaces } = anchorsFor(kind, core.skeleton, core.interfaces, other);
      return /^(skeleton|interface)\./.test(at) && ![...skeleton, ...interfaces].includes(at);
    };
    if (lost(fields.at, false)) fields.at = best(kind, fields.moves);
    if (lost(fields.onAt, true)) fields.onAt = '';
  }

  // While a side of the joint is at a face, a click on one of its part's
  // picks that one. A face the joint has already gives way to a new click only.
  const before = untrack(() => core.selectedRefs);
  $effect(() => {
    const selection = core.selectedRefs;
    const both = fields.at === FACE && fields.onAt === FACE && part === onPart;
    const pick = (side: 'face' | 'onFace', id: string | null, place: string) => {
      if (selection === before && start[side] !== '') return;
      // The same part at both ends: the place of the body that was clicked says which.
      if (both && view.pickedPlace !== place) return;
      const picked = selection.filter((s) => s.part === id && s.kind === 'face').at(-1)?.reference;
      if (picked && 'face' in picked) fields[side] = picked.face;
    };
    if (fields.at === FACE) pick('face', part, fields.moves);
    if (fields.onAt === FACE) pick('onFace', onPart, fields.on);
  });
</script>

{#snippet ends(id: string, unit: string, values: string[])}
  {#each ['lowest', 'highest'] as const as end, i (end)}
    <div class="field">
      <label for={`${id}-${end}`}>{t(`moving.${end}`)}</label>
      <input id={`${id}-${end}`} type="text" spellcheck="false" autocomplete="off" title={t('layout.quantityTitle', { unit })} bind:value={values[i]} />
    </div>
  {/each}
{/snippet}

{#snippet spots(id: string, side: 'at' | 'onAt', of: string | null, face: string)}
  {@const { skeleton, interfaces } = anchorsFor(fields.kind, core.skeleton, core.interfaces, side === 'onAt')}
  <select {id} bind:value={fields[side]}>
    {#if side === 'onAt'}<option value="">{t('moving.onAtSame')}</option>{/if}
    {#if of !== null}
      <optgroup label={partName(of)}>
        {#each ['X', 'Y', 'Z'] as axis (axis)}<option value={`axis.${axis}`}>{t('layout.heldAxis', { axis })}</option>{/each}
        {#if !isBought(of) || fields[side] === FACE}<option value={FACE}>{t('layout.heldFace')}</option>{/if}
      </optgroup>
    {/if}
    {#if skeleton.length > 0}
      <optgroup label={t('layout.skeleton')}>
        {#each skeleton as at (at)}<option value={at}>{anchorName(at)}</option>{/each}
      </optgroup>
    {/if}
    {#if interfaces.length > 0}
      <optgroup label={t('layout.interfaces')}>
        {#each interfaces as at (at)}<option value={at}>{anchorName(at)}</option>{/each}
      </optgroup>
    {/if}
  </select>
  {#if fields[side] === FACE}
    <p class="hint face">
      {#if face !== ''}<b data-face>{face}</b>{/if}
      {t('layout.pickFace', { part: partName(of ?? '') })}
    </p>
  {/if}
{/snippet}

<LayoutCard
  title={joint?.joint ?? t('moving.new')}
  tool="set_moving_joint"
  {input}
  was={joint && jointCall(start)}
  taken={!joint && core.joints.some((one) => one.joint === name) ? name : null}
  label={t(joint ? 'edit.setMoving' : 'edit.addMoving', { name })}
  remove={joint && { input: { name: joint.joint }, label: t('edit.removeMoving', { name: joint.joint }), text: 'layout.remove' }}
>
  {#if core.places.length === 0}
    <p class="hint">{t('moving.noPlace')}</p>
  {:else}
    {#if !joint}
      <div class="field">
        <label for="moving-name">{t('layout.name')}</label>
        <input id="moving-name" type="text" spellcheck="false" autocomplete="off" bind:value={fields.name} oninput={() => (named = true)} />
      </div>
    {/if}
    <div class="field">
      <label for="moving-moves">{t('moving.moves')}</label>
      <select id="moving-moves" value={fields.moves} onchange={(event) => take(event.currentTarget.value)}>
        {#each core.places as { place } (place)}<option value={place}>{calledAt(place, core.places)}</option>{/each}
      </select>
    </div>
    <div class="field">
      <label for="moving-on">{t('moving.on')}</label>
      <select id="moving-on" value={fields.on} onchange={(event) => hang(event.currentTarget.value)}>
        <option value="">{t('moving.project')}</option>
        {#each core.places.filter(({ place }) => place !== fields.moves) as { place } (place)}<option value={place}>{calledAt(place, core.places)}</option>{/each}
      </select>
    </div>
    <div class="field">
      <label for="moving-kind">{t('moving.kindOf')}</label>
      <select id="moving-kind" value={fields.kind} onchange={(event) => act(event.currentTarget.value as MotionKind)}>
        {#each MOTION_KINDS as kind (kind)}<option value={kind}>{t(`moving.kind.${kind}`)}</option>{/each}
      </select>
    </div>
    {#if fields.kind !== 'fixed'}
      <div class="field">
        <label for="moving-at">{t(fields.kind === 'slider' ? 'moving.along' : 'moving.about')}</label>
        {@render spots('moving-at', 'at', part, fields.face)}
      </div>
      <div class="field">
        <label for="moving-on-at">{t('moving.onAt')}</label>
        {@render spots('moving-on-at', 'onAt', onPart, fields.onFace)}
      </div>
      <p class="hint">{t('moving.onAtHint')}</p>
      {#if fields.kind === 'revolute'}
        <div class="field">
          <label for="moving-free">{t('moving.allRound')}</label>
          <input id="moving-free" type="checkbox" bind:checked={fields.free} />
        </div>
        {#if !fields.free}{@render ends('moving-turn', '°', fields.turn)}{/if}
      {:else if fields.kind === 'slider'}
        {@render ends('moving-slide', 'mm', fields.slide)}
      {:else}
        <div class="field">
          <label for="moving-tilt">{t('moving.tiltsBy')}</label>
          <input id="moving-tilt" type="text" spellcheck="false" autocomplete="off" title={t('layout.quantityTitle', { unit: '°' })} bind:value={fields.tilt} />
        </div>
      {/if}
      <p class="hint">{t('moving.rangeHint')}</p>
    {/if}
    <div class="field">
      <label for="moving-why">{t('layout.why')}</label>
      <input id="moving-why" type="text" autocomplete="off" placeholder={joint?.intent?.text ?? t('form.optional')} bind:value={fields.intent} />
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
