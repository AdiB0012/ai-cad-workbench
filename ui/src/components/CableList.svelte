<script lang="ts">
  // The cables of the car (F-406): the user says which two components one
  // connects, and the core says how long it has to be. Each change is one
  // undo step. No model may call `set_cable`: what is connected is the
  // user's to say.
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { cableName, cableText, endKey, endName, endOf, tenths, thingAt } from '../lib/balance';
  import type { BalanceView, CableView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';
  import { lockedBy } from '../lib/menu/design-bar';
  import ActionButton from './ActionButton.svelte';
  import PriceField from './PriceField.svelte';

  let { shown }: { /** The balance as the change on its way leaves it. */ shown: BalanceView } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');

  /** The two ends of the cable to come, '' for one to pick. */
  let from = $state('');
  let to = $state('');
  const ends = $derived(core.balance.ends.map((end) => ({ key: endKey(end), name: endName(core, end) })));
  /** An end that is gone has yet to be picked again. */
  const picked = (key: string) => (ends.some((end) => end.key === key) ? key : '');

  const between = ({ from, to }: Pick<CableView, 'from' | 'to'>) => ({ from: thingAt(core, from), to: thingAt(core, to) });
  const called = (cable: CableView) => t('balance.cable.between', between(cable));

  function whyNotAdded(): MessageKey | null {
    const [a, b] = [picked(from), picked(to)];
    if (a === '' || b === '') return 'balance.cable.whyTwo';
    return a === b ? 'balance.cable.whySame' : lockedBy(core);
  }

  async function add(): Promise<void> {
    if (whyNotAdded() !== null) return;
    const cable = { from: endOf(from), to: endOf(to) };
    const name = cableName(core, cable.from, cable.to, core.balance.cables.map((one) => one.name));
    const result = await core.edit('set_cable', { name, ...cable }, t('balance.cable.addEdit', between(cable)));
    if (result?.ok) from = to = '';
  }

  /** A margin from 0 to 100 %, or `NaN`: a cable without one gets the usual again. */
  function readMargin(text: string): number | null {
    const written = text.trim().replace('%', '').trim().replace(',', '.');
    if (written === '') return null;
    const margin = Number(written);
    return margin >= 0 && margin <= 100 ? margin : Number.NaN;
  }

  async function setMargin({ name, from, to, margin_pct: was }: CableView, margin_pct: number | null): Promise<boolean> {
    if (lockedBy(core) !== null) return false;
    if (margin_pct === was) return true;
    const label = margin_pct === null ? t('balance.cable.addEdit', between({ from, to })) : t('balance.cable.marginEdit', { margin: tenths(margin_pct) });
    const result = await core.edit('set_cable', { name, from, to, ...(margin_pct === null ? {} : { margin_pct }) }, label);
    return result?.ok === true;
  }

  $effect.pre(() => {
    const removes = core.balance.cables.map((cable) =>
      actions.register({
        id: `balance.cable.remove.${cable.name}`,
        label: () => 'balance.cable.remove',
        title: () => 'balance.cable.removeTitle',
        params: () => ({ cable: called(cable) }),
        enabled: () => lockedBy(core) === null,
        why: () => lockedBy(core),
        run: () => void core.edit('set_cable', { name: cable.name }, t('balance.cable.removeEdit')),
      }),
    );
    removes.push(
      actions.register({
        id: 'balance.cable.add',
        label: () => 'balance.cable.add',
        title: () => 'balance.cable.addTitle',
        palette: false,
        enabled: () => whyNotAdded() === null,
        why: whyNotAdded,
        run: () => void add(),
      }),
    );
    return () => removes.forEach((remove) => remove());
  });
</script>

{#if ends.length > 1 || shown.cables.length > 0}
  <section class="card" aria-label={t('balance.cables')} data-card="cables">
    <h3>{t('balance.cables')}</h3>
    {#if shown.cables.length === 0}<p class="hint">{t('balance.cables.none')}</p>{/if}
    <ul>
      {#each shown.cables as cable (cable.name)}
        {@const { cut, detail } = cableText(cable)}
        <li data-cable={cable.name}>
          <p class="main"><span>{called(cable)}</span> <strong>{cut}</strong></p>
          <p class="hint">{detail}</p>
          <div class="row">
            <span class="hint">{t('balance.cable.margin')}</span>
            <span class="field">
              <PriceField label={t('balance.cable.marginOf', { cable: called(cable) })} held={tenths(cable.margin_pct)} read={readMargin} wrong="balance.cable.marginWrong" send={(margin) => setMargin(cable, margin)} />
            </span>
            <span class="hint">%</span>
            <ActionButton id={`balance.cable.remove.${cable.name}`} variant="text" />
          </div>
        </li>
      {/each}
    </ul>
    {#if shown.cables.some(({ run }) => run && !run.plugs_known)}<p class="hint">{t('balance.cable.middle')}</p>{/if}
    {#if ends.length > 1}
      <div class="add">
        <label>
          <span>{t('balance.cable.from')}</span>
          <select value={picked(from)} onchange={(event) => (from = event.currentTarget.value)}>
            <option value="">{t('balance.cable.pick')}</option>
            {#each ends as { key, name } (key)}<option value={key}>{name}</option>{/each}
          </select>
        </label>
        <label>
          <span>{t('balance.cable.to')}</span>
          <select value={picked(to)} onchange={(event) => (to = event.currentTarget.value)}>
            <option value="">{t('balance.cable.pick')}</option>
            {#each ends as { key, name } (key)}<option value={key}>{name}</option>{/each}
          </select>
        </label>
        <ActionButton id="balance.cable.add" variant="text" />
      </div>
    {/if}
  </section>
{:else if core.balance.placed}
  <section class="card" aria-label={t('balance.cables')} data-card="cables">
    <h3>{t('balance.cables')}</h3>
    <p class="hint">{t('balance.cables.noEnds')}</p>
  </section>
{/if}

<style>
  .card {
    border: 1px solid var(--card-line);
    border-radius: 10px;
    background: var(--card);
    box-shadow: var(--elev-1);
    padding: 8px 12px 10px;
  }
  h3 {
    margin: 0 0 2px;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li {
    padding: 4px 0 6px;
  }
  li + li {
    border-top: 1px solid var(--divider);
  }
  .main {
    display: flex;
    align-items: baseline;
    gap: 12px;
    margin: 0;
    overflow-wrap: anywhere;
  }
  .main strong {
    flex: none;
    margin-left: auto;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .hint {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .row {
    display: flex;
    align-items: baseline;
    gap: 6px;
    padding-top: 3px;
  }
  .field {
    flex: 0 1 56px;
    min-width: 0;
  }
  .row :global(.tb),
  .add :global(.tb) {
    padding: 3px 6px;
    font-weight: 500;
    color: var(--accent);
  }
  .row :global(.tb) {
    margin-left: auto;
    margin-right: -6px;
  }
  .add :global(.tb:disabled) {
    color: var(--muted);
  }
  .add {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
    margin-top: 6px;
    padding-top: 8px;
    border-top: 1px solid var(--divider);
  }
  .add :global(.tb) {
    margin-left: -6px;
  }
  label {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
  }
  label span {
    flex: none;
    width: 32px;
    color: var(--muted);
  }
  /* A long name ends in dots: the panel does not get wider for it. */
  select {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    box-sizing: border-box;
    font: inherit;
    padding: 4px 8px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
</style>
