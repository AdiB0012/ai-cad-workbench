<script lang="ts">
  // The form of one moving joint (F-111): which part moves, on what it hangs,
  // how it moves, about what or along what, and how far. Where the joint is
  // comes from a name, never from typed coordinates (F-119): an axis or a face
  // of the part, the skeleton or an interface. A face is picked in the view
  // while the form is open. It sends `set_moving_joint`.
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
  const anchors = $derived(anchorsFor(fields.kind, core.skeleton, core.interfaces));
  const part = $derived(placeOf(fields.moves)?.part ?? fields.moves);
  /** A component stands as it comes: it has no face that a rebuild made. */
  const isBought = $derived(core.parts.some((p) => p.id === part && p.bought));

  /** Another part: its joint is at what it stands on, and has its name. */
  function take(moves: string): void {
    fields.moves = moves;
    fields.face = '';
    if (fields.on === moves) fields.on = '';
    if (!joint && !named) fields.name = freeJoint(moves, core.joints);
    fields.at = best(fields.kind, moves);
  }

  /** Another way to move: where the joint is stays, if it can be there. */
  function act(kind: MotionKind): void {
    fields.kind = kind;
    const { skeleton, interfaces } = anchorsFor(kind, core.skeleton, core.interfaces);
    if (/^(skeleton|interface)\./.test(fields.at) && ![...skeleton, ...interfaces].includes(fields.at)) fields.at = best(kind, fields.moves);
  }

  // While the joint is at a face, a click on one of the part's picks that
  // one. A face the joint has already gives way to a new click only.
  const before = untrack(() => core.selectedRefs);
  $effect(() => {
    const selection = core.selectedRefs;
    if (fields.at !== FACE || (selection === before && start.face !== '')) return;
    const picked = selection.filter((s) => s.part === part && s.kind === 'face').at(-1)?.reference;
    if (picked && 'face' in picked) fields.face = picked.face;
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
      <select id="moving-on" bind:value={fields.on}>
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
        <select id="moving-at" bind:value={fields.at}>
          <optgroup label={partName(part)}>
            {#each ['X', 'Y', 'Z'] as axis (axis)}<option value={`axis.${axis}`}>{t('layout.heldAxis', { axis })}</option>{/each}
            {#if !isBought || fields.at === FACE}<option value={FACE}>{t('layout.heldFace')}</option>{/if}
          </optgroup>
          {#if anchors.skeleton.length > 0}
            <optgroup label={t('layout.skeleton')}>
              {#each anchors.skeleton as at (at)}<option value={at}>{anchorName(at)}</option>{/each}
            </optgroup>
          {/if}
          {#if anchors.interfaces.length > 0}
            <optgroup label={t('layout.interfaces')}>
              {#each anchors.interfaces as at (at)}<option value={at}>{anchorName(at)}</option>{/each}
            </optgroup>
          {/if}
        </select>
        {#if fields.at === FACE}
          <p class="hint face">
            {#if fields.face !== ''}<b data-face>{fields.face}</b>{/if}
            {t('layout.pickFace', { part: partName(part) })}
          </p>
        {/if}
      </div>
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
