<script lang="ts">
  // The form of a car's steering (F-412): between which king pins and before
  // which rear axle it works, what moves it, how far the inner wheel turns
  // and how far the servo does. The core works out every length, and while
  // the user types it answers with the picture from above. A lock that cannot
  // be reached is refused with the largest one that can. It sends
  // `set_steering`.
  import { getContext, untrack } from 'svelte';
  import type { SteeringView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import { isRocker, leans, offersOf, servosOf, steeringCall, steeringFields, steeringMeasure, USUAL_TURN_DEG, type SteeringFields } from '../lib/steering';
  import LayoutCard from './LayoutCard.svelte';
  import SteeringFacts from './SteeringFacts.svelte';

  let { steering }: { steering: SteeringView | null } = $props();

  const core = getContext<CoreState>('core');
  // The card is made for one steering with these values: the panel makes
  // another card when they change.
  const start = untrack(() => steeringFields(steering, core));
  let fields = $state(untrack(() => ({ ...start })));
  const offers = $derived(offersOf(core.skeleton, core.steering));
  const servos = $derived(servosOf(core.bought));
  const input = $derived(steeringCall(fields, core.skeleton));
  const was = $derived(steering?.as_made ? steeringCall(start, core.skeleton) : null);
  const name = $derived(fields.name.trim());
  const rocker = $derived(isRocker(fields.at, core.skeleton));
  /** Whether the fields still say what the steering is: then its own picture stays. */
  const same = $derived(JSON.stringify(input) === JSON.stringify(was));

  /** Whether the form found the king pins and the rear axle by itself. */
  const found = ![start.left, start.right, start.rear].includes('');
  /** Whether the wheels of the steering stand otherwise than straight. */
  const standing = start.ackermann !== '100' || [start.camber, start.toe, start.caster, start.kingpin].some((angle) => Number(angle) !== 0);

  /** A servo of the project says itself how far it turns. A steering that is there keeps the turn it was made with. */
  function drive(servo: string): void {
    fields.servo = servo;
    fields.turn = servo !== '' ? '' : steering ? start.turn : String(USUAL_TURN_DEG);
  }

  /** The fields that take a number or an expression. */
  type Typed = Exclude<keyof SteeringFields, 'name' | 'left' | 'right' | 'rear' | 'at' | 'servo' | 'lower' | 'upper' | 'intent'>;
</script>

{#snippet pick(field: 'left' | 'right' | 'rear' | 'lower' | 'upper', names: string[])}
  <div class="field">
    <label for={`steering-${field}`}>{t(`steering.${field}`)}</label>
    <select id={`steering-${field}`} bind:value={fields[field]}>
      {#if fields[field] === ''}<option value="">{t('steering.pick')}</option>{/if}
      {#each names as one (one)}<option value={one}>{one}</option>{/each}
    </select>
  </div>
{/snippet}

{#snippet typed(field: Typed, label: MessageKey, unit: string, hint: MessageKey | null = null, placeholder = '')}
  <div class="field">
    <label for={`steering-${field}`}>{t(label)}</label>
    <input
      id={`steering-${field}`}
      type="text"
      spellcheck="false"
      autocomplete="off"
      title={t('layout.quantityTitle', { unit })}
      aria-describedby={hint ? `steering-${field}-hint` : undefined}
      {placeholder}
      bind:value={fields[field]}
    />
    {#if hint}<p class="hint" id={`steering-${field}-hint`}>{t(hint)}</p>{/if}
  </div>
{/snippet}

<LayoutCard
  tall
  title={steering?.name ?? t('steering.new')}
  tool="set_steering"
  {input}
  {was}
  taken={!steering && core.steering.some((one) => one.name === name) ? name : null}
  label={t(steering ? 'edit.setSteering' : 'edit.addSteering', { name })}
  remove={steering && { input: { name: steering.name }, label: t('edit.removeSteering', { name: steering.name }), text: 'layout.remove' }}
>
  {#if steering && !steering.as_made}<p class="hint">{t('steering.byHand')}</p>{/if}
  {#if !steering}
    <div class="field">
      <label for="steering-name">{t('layout.name')}</label>
      <input id="steering-name" type="text" spellcheck="false" autocomplete="off" bind:value={fields.name} />
    </div>
  {/if}
  {@render typed('lock', 'steering.lock', '°', 'steering.lockHint')}
  {#if servos.length > 0}
    <div class="field">
      <label for="steering-servo">{t('steering.servo')}</label>
      <select id="steering-servo" value={fields.servo} onchange={(event) => drive(event.currentTarget.value)}>
        <!-- A steering keeps how far its servo turns, and not which one it is. -->
        <option value="">{t(steering ? 'steering.servoKept' : 'steering.servoOther')}</option>
        {#each servos as part (part)}<option value={part}>{partName(part)}</option>{/each}
      </select>
    </div>
  {/if}
  {@render typed('turn', 'steering.turn', '°', 'steering.turnHint', fields.servo === '' ? '' : t('steering.turnOwn'))}
  <div class="field">
    <label for="steering-at">{t('steering.at')}</label>
    <select id="steering-at" bind:value={fields.at} aria-describedby="steering-at-hint">
      {#if fields.at === ''}<option value="">{t('steering.pick')}</option>{/if}
      {#if offers.racks.length > 0}
        <optgroup label={t('steering.rackAt')}>
          {#each offers.racks as one (one)}<option value={one}>{one}</option>{/each}
        </optgroup>
      {/if}
      {#if offers.rockers.length > 0}
        <optgroup label={t('steering.rockerAt')}>
          {#each offers.rockers as one (one)}<option value={one}>{one}</option>{/each}
        </optgroup>
      {/if}
    </select>
    {#if fields.at !== ''}<p class="hint" id="steering-at-hint">{t(rocker ? 'steering.atHint.rocker' : 'steering.atHint.rack')}</p>{/if}
  </div>
  {#if rocker}
    {@render typed('apart', 'steering.apart', 'mm', 'steering.apartHint')}
  {:else}
    {@render typed('rod', 'steering.rod', 'mm', 'steering.rodHint')}
    {@render typed('horn', 'steering.horn', 'mm', null, t('steering.hornAny'))}
  {/if}
  <details open={!found}>
    <summary>{t('steering.car')} <span class="found">{[fields.left, fields.right, fields.rear].filter((one) => one !== '').join(', ')}</span></summary>
    {@render pick('left', offers.pins)}
    {@render pick('right', offers.pins)}
    {@render pick('rear', offers.rear)}
  </details>
  <details open={standing}>
    <summary>{t('steering.stand')}</summary>
    {@render typed('ackermann', 'steering.ackermann', '%', 'steering.ackermannHint')}
    {@render typed('camber', 'moving.angle.camber', '°', 'moving.angleHint.camber', '0')}
    {@render typed('toe', 'moving.angle.toe', '°', 'moving.angleHint.toe', '0')}
    {@render typed('caster', 'moving.angle.caster', '°', 'moving.angleHint.caster', '0')}
    {@render typed('kingpin', 'moving.angle.kingpin', '°', 'moving.angleHint.kingpin', '0')}
    {#if leans(fields)}
      {@render pick('lower', offers.level)}
      {@render pick('upper', offers.level)}
      <p class="hint">{t('steering.ballsHint')}</p>
    {/if}
  </details>
  <div class="field">
    <label for="steering-why">{t('layout.why')}</label>
    <input id="steering-why" type="text" autocomplete="off" placeholder={t('form.optional')} bind:value={fields.intent} />
  </div>
  {#if same && steering?.measure}<SteeringFacts measure={steering.measure} />{/if}
  {#snippet answered(result)}
    {@const measure = steeringMeasure(result.measure)}
    {#if measure}<SteeringFacts {measure} />{/if}
  {/snippet}
</LayoutCard>

<style>
  details {
    margin: 0;
  }
  details > :global(.field) {
    margin-top: 8px;
  }
  /* A sentence below each field, as wide as the card: the picture stays in view. */
  .field > .hint {
    grid-column: 1 / -1;
  }
  summary {
    cursor: pointer;
    overflow-wrap: anywhere;
  }
  .found {
    display: block;
    font-size: 11px;
    color: var(--muted);
  }
</style>
