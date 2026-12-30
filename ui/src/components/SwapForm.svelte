<script lang="ts">
  // The form that puts another bought component in the place of one that is
  // there (F-405; docs/architecture.md, "Components to build around"): the
  // others of its kind in the library with what they have otherwise, and for
  // the picked one what follows it and what no longer fits, as the core
  // rebuilt and measured it. The view shows the change as a ghost meanwhile.
  // "Swap" makes the same call as the AI, one undo step (AC-23). What the app
  // cannot solve by itself the assistant can be asked to repair in the same
  // click. Names come from the library and show as text (F-810).
  import { getContext, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { whyNotAsk } from '../lib/ask';
  import { componentTitle, unmeasuredText } from '../lib/component-text';
  import type { ComponentSwaps, FeatureView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { Draft } from '../lib/menu/draft.svelte';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { partName } from '../lib/names.svelte';
  import { differences, followsRows, inShort, misfitsIn, othersRebuilt, repairable, swapCall } from '../lib/swap';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import ChangeRows from './ChangeRows.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import ToolAnswer from './ToolAnswer.svelte';
  import ToolPanel from './ToolPanel.svelte';

  let { part, feature }: { part: string; feature: FeatureView } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');
  const view = getContext<View>('view');

  const at = $derived({ part, feature: feature.id });
  /** The core's newest answer, and whether it could not give one. */
  let swaps = $state.raw<ComponentSwaps | null>(null);
  let failed = $state(false);
  let picked = $state('');
  let frame = $state<HTMLElement>();
  let foot = $state(0);
  /** Counts what was asked, so only the newest answer shows. */
  let asked = 0;

  // The library and the prices can change while the form is open, and so can
  // the component that is there, as by an undo.
  $effect(() => {
    void core.components;
    void core.project?.revision;
    const { part: held, feature: id } = at;
    if (untrack(() => menu.sending)) return;
    const mine = (asked += 1);
    void core.componentSwaps(held, id).then(async (answer) => {
      if (mine !== asked) return;
      const first = swaps === null;
      failed = 'code' in answer;
      if ('code' in answer) return;
      swaps = answer;
      await tick();
      if (first) frame?.querySelector<HTMLElement>('input, button')?.focus();
    });
  });

  const chosen = $derived(swaps?.others.find((other) => other.id === picked) ?? null);
  const call = $derived(chosen && swapCall(at, chosen.id));
  const draft = new Draft(core, menu, () => call && [call]);
  const was = $derived(swaps ? componentTitle(swaps.was.spec) : '');
  const rows = $derived(swaps && chosen ? differences(swaps, chosen).map(({ name, was: before, is: after }) => ({ label: name, before, after, note: null })) : []);
  /** What the core made of the pick: `null` until it has answered, and where it refuses it. */
  const made = $derived(draft.shown?.result?.ok ? draft.shown.result : null);
  /** What it says of the swap. Which sizes of the new one nobody has measured the library knows, and the Checks tab still speaks of the old one. */
  const said = $derived(made && { ...made, measure: {}, warnings: made.warnings.filter(({ code }) => code !== 'COMPONENT_UNMEASURED') });
  const misfits = $derived(made ? misfitsIn(made.warnings) : []);
  const unmeasured = $derived(core.components.components.find(({ id }) => id === picked)?.unmeasured ?? []);
  const holesDiffer = $derived(chosen?.differs.some((what) => what === 'mount' || what === 'eyes') ?? false);
  const follows = $derived(made && menu.draft ? followsRows(menu.draft, at, core, holesDiffer) : []);
  const beside = $derived(made && menu.draft ? othersRebuilt(menu.draft, at) : []);

  function cancel(): void {
    if (!menu.sending) menu.bar = null;
  }

  /** Swaps it, and with `ask` has the assistant repair what the swap leaves. */
  async function apply(ask: boolean): Promise<void> {
    if (!chosen) return;
    const is = componentTitle(chosen.spec);
    if (!(await draft.send(t('edit.swap', { was, is })))) return;
    menu.bar = null;
    if (!ask) return;
    view.showAssistant();
    await core.askAboutSwap(t('swap.askText', { was, is, part: partName(part) }));
  }

  $effect.pre(() => {
    const removes = [
      actions.register({ id: 'swap.apply', label: () => 'swap.apply', palette: false, enabled: () => draft.ready, run: () => void apply(false) }),
      actions.register({
        id: 'swap.applyAsk',
        label: () => 'swap.applyAsk',
        title: () => 'swap.applyAskTitle',
        palette: false,
        enabled: () => draft.ready && whyNotAsk(core) === null,
        why: () => whyNotAsk(core),
        run: () => void apply(true),
      }),
      actions.register({ id: 'swap.cancel', label: () => 'form.cancel', palette: false, enabled: () => !menu.sending, run: cancel }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing && event.target instanceof HTMLInputElement) {
      event.preventDefault();
      actions.run('swap.apply');
    }
  }
</script>

<ToolPanel title={t('swap.title')} oncancel={cancel}>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="fields" bind:this={frame} style:--foot="{foot}px" {onkeydown}>
    {#if swaps}<p class="about">{t('swap.about', { component: was, part: partName(part) })}</p>{/if}
    {#if failed}
      <p class="about">{t('failure.no_component')}</p>
    {:else if swaps?.others.length === 0}
      <p class="about">{t('swap.noOthers')}</p>
      <div><ActionButton id="library.open" variant="text" tone="secondary" /></div>
    {:else if swaps}
      <div class="others" role="radiogroup" aria-label={t('swap.others')}>
        {#each swaps.others as other (other.id)}
          <label class:on={other.id === picked}>
            <input type="radio" name="swap-other" value={other.id} bind:group={picked} disabled={menu.sending} />
            <span class="other">
              <span class="name">{componentTitle(other.spec)}</span>
              <span class="has">{inShort(other)}</span>
            </span>
          </label>
        {/each}
      </div>
    {/if}
    {#if chosen && unmeasured.length > 0}<p class="about">{unmeasuredText(unmeasured)}</p>{/if}
    {#if said}
      <section>
        <h3>{t(misfits.length > 0 ? 'swap.misfits' : 'swap.fitting')}</h3>
        {#if misfits.length === 0}<p class="about" role="status">{t('swap.fits')}</p>{/if}
        <EditResultLine result={said} />
        {#if repairable(misfits)}<div><ActionButton id="swap.applyAsk" variant="text" tone="secondary" /></div>{/if}
      </section>
    {/if}
    {#if rows.length > 0}
      <section>
        <h3>{t('swap.different')}</h3>
        <ChangeRows {rows} label={t('swap.different')} />
      </section>
    {/if}
    {#if made}
      <section>
        <h3>{t('swap.follows')}</h3>
        {#if follows.length > 0}
          <ChangeRows rows={follows} label={t('swap.follows')} />
        {:else}
          <p class="about">{t('swap.followsNone')}</p>
        {/if}
        {#if beside.length > 0}<p class="about">{t('swap.beside', { parts: beside.join(', ') })}</p>{/if}
      </section>
    {/if}
  </div>
  <ToolAnswer {draft} of="swap" brief bind:height={foot} />
</ToolPanel>

<style>
  .fields {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .about {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  /* A long list scrolls by itself, so what the pick comes to stays near it. */
  .others {
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-height: 30vh;
    overflow-y: auto;
  }
  label {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 6px 8px;
    border: 1px solid transparent;
    border-radius: 7px;
  }
  label:hover {
    background: var(--sunken);
  }
  label.on {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  input {
    flex: none;
    margin: 3px 0 0;
  }
  .other {
    display: flex;
    flex-direction: column;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .name {
    font-weight: 500;
  }
  .has {
    font-size: 12px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  section {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-top: 8px;
    border-top: 1px solid var(--divider);
    font-size: 12px;
  }
  h3 {
    margin: 0;
    font-size: 12px;
    font-weight: 600;
  }
</style>
