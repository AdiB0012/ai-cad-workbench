<script lang="ts">
  // One cut in the form of a part's cuts (F-803, F-507): the axis it lies
  // across, its place, and the joint there, with the way to another one.
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { Axis3, SplitMeasure } from '../lib/core';
  import { t } from '../lib/i18n/index.svelte';
  import { jointName } from '../lib/joints/choice';
  import { AXES, type CutRow } from '../lib/menu/cuts';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';
  import ToolField from './ToolField.svelte';

  let {
    row,
    number,
    numberOf,
    joints,
    picked,
    onpick,
    onplace,
    onturn,
    onjoint,
    onremove,
  }: {
    row: CutRow;
    number: number;
    /** The number of another cut in the form. */
    numberOf: (cut: string) => number;
    /** What joins the pieces that meet here, as the core made it last. */
    joints: SplitMeasure['joints'];
    picked: boolean;
    onpick: () => void;
    onplace: (at: string) => void;
    onturn: (across: Axis3) => void;
    /** Opens the joint picker, or `null` while the cut has no place. */
    onjoint: (() => void) | null;
    onremove: () => void;
  } = $props();

  const actions = getContext<Actions>('actions');
  const menu = getContext<EditMenu>('menu');

  /** Each kind of joint there, with how many of it. */
  const stands = $derived.by(() => {
    const kinds = new Map<string, number>();
    for (const { kind, count } of joints) kinds.set(jointName(kind), (kinds.get(jointName(kind)) ?? 0) + count);
    return [...kinds].map(([joint, count]) => (count > 1 ? t('split.jointCount', { joint, count }) : joint)).join(', ');
  });
  /** The cuts it is kept to one side of. */
  const sides = $derived(row.within.map(({ cut, side }) => t(`cuts.only.${side}`, { number: String(numberOf(cut)) })).join(', '));

  $effect.pre(() => {
    const { id } = row;
    const params = () => ({ number: String(number) });
    const removes = [
      actions.register({ id: `cuts.remove.${id}`, label: () => 'cuts.remove', params, palette: false, enabled: () => !menu.sending, run: () => onremove() }),
      actions.register({
        id: `cuts.joint.${id}`,
        label: () => 'cuts.joint',
        title: () => 'cuts.jointTitle',
        params,
        palette: false,
        enabled: () => !menu.sending && onjoint !== null,
        run: () => onjoint?.(),
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });
</script>

<div class="cut" class:picked role="group" aria-label={t('cuts.cut', { number: String(number) })} data-cut={row.id} onfocusin={onpick}>
  <div class="line">
    <span class="number">{t('cuts.cut', { number: String(number) })}</span>
    <ActionButton id={`cuts.remove.${row.id}`}><Icon name="close" size={12} /></ActionButton>
  </div>
  <ToolField name={t('cuts.at')} control={`cut-at-${row.id}`} unit="mm">
    <select aria-label={t('cuts.across')} value={row.across} onchange={(event) => onturn(event.currentTarget.value as Axis3)}>
      {#each AXES as axis (axis)}<option value={axis}>{axis}</option>{/each}
    </select>
    <input id={`cut-at-${row.id}`} type="text" spellcheck="false" autocomplete="off" value={row.at} oninput={(event) => onplace(event.currentTarget.value)} />
  </ToolField>
  {#if sides !== ''}<p>{sides}</p>{/if}
  <div class="line joint">
    <span>{stands === '' ? t('cuts.noJoint') : stands}{#if row.joint === null && stands !== ''}<span class="by">{t('cuts.byApp')}</span>{/if}</span>
    <ActionButton id={`cuts.joint.${row.id}`} variant="text" />
  </div>
</div>

<style>
  .cut {
    --label: 40px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 4px 4px 6px 10px;
    border: 1px solid var(--card-line);
    border-radius: 8px;
    background: var(--card);
  }
  .cut.picked {
    border-color: var(--accent);
  }
  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .number {
    font-weight: 600;
  }
  .joint {
    font-size: 12px;
  }
  .by {
    display: block;
    color: var(--muted);
  }
  p {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
  select {
    flex: none;
    font: inherit;
    padding: 4px 6px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
</style>
