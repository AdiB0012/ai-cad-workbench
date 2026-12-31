<script lang="ts">
  // The form of one interface between parts (F-118): where it lies on the
  // skeleton, its holes or places with what joins the parts there, and its
  // outline. It sends `set_interface`, and every part that takes a side follows. The
  // inspector beside it lists those parts.
  import { getContext, untrack } from 'svelte';
  import type { InterfaceView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { FITS, freeHole, interfaceCall, interfaceEdit, interfaceFields, INTO, type InterfaceJoint, JOINTS, type JointSize, mayLack, points, SIZES, USES, usualFit } from '../lib/interfaces';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';
  import LayoutCard from './LayoutCard.svelte';
  import TripleField from './TripleField.svelte';

  let { shared }: { shared: InterfaceView | null } = $props();

  const core = getContext<CoreState>('core');
  const planes = $derived(core.skeleton.filter((e) => e.kind === 'plane'));
  // The card is made for one interface with these values: the panel makes
  // another card for another one, and when the values change.
  const start = untrack(() => interfaceFields(shared, core.skeleton.find((e) => e.kind === 'plane')?.name ?? ''));
  let fields = $state(untrack(() => ({ ...start, at: [...start.at], holes: start.holes.map((hole) => ({ ...hole })) })));
  const input = $derived(interfaceEdit(interfaceCall(fields), shared));
  const name = $derived(fields.name.trim());
  const mm = $derived(t('layout.quantityTitle', { unit: 'mm' }));
  /** Holes lie where they lie; a hook, a tail or a guide points a way as well. */
  const pointing = $derived(points(fields.joint));
</script>

{#snippet size(id: string, label: string, key: JointSize | 'long' | 'wide' | 'corner' | 'round', optional = false)}
  <div class="field">
    <label for={id}>{label}</label>
    <input {id} type="text" spellcheck="false" autocomplete="off" title={mm} placeholder={optional ? t('form.optional') : undefined} bind:value={fields[key]} />
  </div>
{/snippet}

<LayoutCard
  title={shared?.name ?? t('interface.new')}
  tool="set_interface"
  {input}
  was={shared && interfaceEdit(interfaceCall(start), shared)}
  taken={!shared && core.interfaces.some((i) => i.name === name) ? name : null}
  label={t(shared ? 'edit.setInterface' : 'edit.addInterface', { name })}
  remove={shared && { input: { name: shared.name }, label: t('edit.removeInterface', { name }), text: 'layout.remove' }}
>
  {#if planes.length === 0}
    <p class="hint">{t('interface.noPlane')}</p>
    <ActionButton id="layout.addElement" variant="text" tone="secondary">{t('layout.addElementText')}</ActionButton>
  {:else}
    {#if !shared}
      <div class="field">
        <label for="interface-name">{t('layout.name')}</label>
        <input id="interface-name" type="text" spellcheck="false" autocomplete="off" placeholder="motor_mount" bind:value={fields.name} />
      </div>
    {/if}
    <div class="field">
      <label for="interface-on">{t('interface.on')}</label>
      <select id="interface-on" bind:value={fields.on}>
        {#each planes as { name } (name)}<option value={name}>{name}</option>{/each}
      </select>
    </div>
    <TripleField name={t('interface.middle')} unit="mm" bind:values={fields.at} />
    <div class="field">
      <label for="interface-turn">{t('layout.turn')}</label>
      <input id="interface-turn" type="text" spellcheck="false" autocomplete="off" title={t('layout.quantityTitle', { unit: '°' })} bind:value={fields.turn} />
    </div>
    <div class="holes" role="group" aria-label={t(pointing ? 'interface.places' : 'interface.holes')}>
      <span class="name">{t(pointing ? 'interface.places' : 'interface.holes')}</span>
      {#each fields.holes as hole, i (i)}
        <div class="hole" class:pointing data-hole={hole.id}>
          <input
            class="id"
            type="text"
            spellcheck="false"
            autocomplete="off"
            aria-label={t(pointing ? 'interface.placeName' : 'interface.holeName', { n: i + 1 })}
            bind:value={hole.id}
          />
          {#each ['x', 'y'] as const as axis (axis)}
            <input
              type="text"
              spellcheck="false"
              autocomplete="off"
              title={/[a-z]/i.test(hole[axis]) ? hole[axis] : mm}
              aria-label={t(pointing ? 'interface.placeAt' : 'interface.holeAt', { hole: hole.id, axis: axis.toUpperCase() })}
              bind:value={hole[axis]}
            />
          {/each}
          {#if pointing}
            <span class="way">{t('interface.way')}</span>
            <input
              class="angle"
              type="text"
              spellcheck="false"
              autocomplete="off"
              title={t('interface.towardTitle')}
              aria-label={t('interface.toward', { hole: hole.id })}
              bind:value={hole.toward}
            />
            <span class="unit">°</span>
          {/if}
          <button
            type="button"
            class="ib"
            title={t(pointing ? 'interface.removePlace' : 'interface.removeHole', { hole: hole.id })}
            aria-label={t(pointing ? 'interface.removePlace' : 'interface.removeHole', { hole: hole.id })}
            onclick={() => (fields.holes = fields.holes.filter((_, at) => at !== i))}
          >
            <Icon name="close" size={12} />
          </button>
        </div>
      {/each}
      <button type="button" class="tb more" onclick={() => (fields.holes = [...fields.holes, { id: freeHole(fields.holes), x: '', y: '', toward: '0' }])}>
        {t(pointing ? 'interface.addPlace' : 'interface.addHole')}
      </button>
      {#if fields.joint !== 'screws' && fields.joint !== 'pins'}<p class="hint">{t(`interface.pointsHint.${fields.joint}`)}</p>{/if}
    </div>
    {#if fields.holes.length > 0}
      <div class="wide">
        <label for="interface-joint">{t('interface.joint')}</label>
        <select id="interface-joint" bind:value={fields.joint} onchange={(event) => (fields.fit = usualFit(event.currentTarget.value as InterfaceJoint))}>
          {#each JOINTS as joint (joint)}<option value={joint}>{t(`interface.kind.${joint}`)}</option>{/each}
        </select>
      </div>
      {#if fields.joint === 'screws'}
        <div class="field">
          <label for="interface-size">{t('interface.size')}</label>
          <input id="interface-size" type="text" spellcheck="false" autocomplete="off" placeholder="M3" bind:value={fields.size} />
        </div>
        <div class="wide">
          <label for="interface-into">{t('interface.into')}</label>
          <select id="interface-into" bind:value={fields.into}>
            {#each INTO as into (into)}<option value={into}>{t(`option.${into}`)}</option>{/each}
          </select>
        </div>
      {:else}
        {#each SIZES[fields.joint] as key (key)}
          {@render size(`interface-${key}`, t(`field.${key}_mm`), key, mayLack(fields.joint, key))}
        {/each}
        {#if fields.joint === 'snap_fit'}
          <div class="wide">
            <label for="interface-use">{t('field.use')}</label>
            <select id="interface-use" bind:value={fields.use}>
              {#each USES as use (use)}<option value={use}>{t(`option.${use}`)}</option>{/each}
            </select>
          </div>
        {/if}
        <div class="field">
          <label for="interface-fit">{t('field.fit')}</label>
          <select id="interface-fit" bind:value={fields.fit}>
            {#each FITS as fit (fit)}<option value={fit}>{t(`option.${fit}`)}</option>{/each}
          </select>
        </div>
      {/if}
    {/if}
    <div class="field">
      <label for="interface-outline">{t('interface.outline')}</label>
      <select id="interface-outline" bind:value={fields.outline}>
        <option value="none">{t('interface.shape.none')}</option>
        <option value="rect">{t('interface.shape.rect')}</option>
        <option value="circle">{t('interface.shape.circle')}</option>
      </select>
    </div>
    {#if fields.outline === 'rect'}
      {@render size('interface-long', t('field.length_mm'), 'long')}
      {@render size('interface-wide', t('interface.width'), 'wide')}
      {@render size('interface-corner', t('interface.corner'), 'corner', true)}
    {:else if fields.outline === 'circle'}
      {@render size('interface-round', t('field.diameter_mm'), 'round')}
    {/if}
    <div class="field">
      <label for="interface-why">{t('layout.why')}</label>
      <input id="interface-why" type="text" autocomplete="off" placeholder={shared?.intent?.text ?? t('form.optional')} bind:value={fields.intent} />
    </div>
    {#if shared}<p class="hint">{t('interface.takeHint')}</p>{/if}
  {/if}
</LayoutCard>

<style>
  /* The name above, so the values of a row have room in a narrow panel. */
  .holes {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .name,
  .wide label {
    color: var(--muted);
  }
  /* What joins the parts, and what holds the screws, are long words. */
  .wide {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .hole {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .hole .id {
    flex: 0 0 38px;
  }
  /* Its direction below it: four values in one row leave no room for any. */
  .hole.pointing {
    display: grid;
    grid-template-columns: 38px 1fr 1fr 20px;
  }
  .hole.pointing + .hole {
    margin-top: 4px;
  }
  .hole .way {
    grid-column: 1 / 3;
    grid-row: 2;
    text-align: right;
  }
  .hole .angle,
  .hole .unit {
    grid-row: 2;
  }
  .hole.pointing .ib {
    grid-column: 4;
    grid-row: 1;
  }
  .way,
  .unit {
    color: var(--muted);
  }
  .ib {
    flex: none;
    padding: 4px;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--muted);
  }
  .ib:hover {
    background: var(--hover);
  }
  .more {
    align-self: flex-start;
    padding: 2px 0;
    font-size: 12px;
    color: var(--accent);
  }
</style>
