<script lang="ts">
  // "Optimize for printing", Print prep's tab beside the assistant (F-505,
  // F-506): the best way to lay a part down first, then each change it still
  // needs with its reason and a checkbox, what is left alone, and what the
  // print takes before and after. The viewport shows all that is ticked, and
  // Apply is one undo step. A part that is good says so.
  // The core finds, tries and stages; this shows its optimize slice. Names
  // come from the model and show as text, never as HTML (F-810).
  import { getContext, tick } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { fixText } from '../lib/fixes';
  import { partName } from '../lib/names.svelte';
  import { changeReason, choiceNote, choiceText, facts, findingsThen, isGood, leftText, pickedChoice } from '../lib/optimize';
  import { AXES, loadText } from '../lib/orientation';
  import { partShown } from '../lib/print-prep';
  import { plainMessage } from '../lib/refusal';
  import { slicedBy, sliceState, whyNotSliced } from '../lib/slicing';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';
  import Working from './Working.svelte';

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  const found = $derived(core.optimize);
  const shown = $derived(partShown(core, view)?.id ?? null);
  const part = $derived(found?.part ?? shown);
  const choice = $derived(found && pickedChoice(found));
  const good = $derived(found !== null && isGood(found));
  const rows = $derived(found && !found.searching ? facts(core, found) : []);
  const left = $derived(found ? findingsThen(core, found) : null);
  const sliced = $derived(core.slicing.parts.find((row) => row.part === part));
  const noSlicer = $derived(core.slicing.on && core.slicer.looked && core.slicer.in_use === null && core.slicer.found.length === 0);
  /** The main load decides which inside corners are weak. Until the user names its axis, the app rounds none. */
  const load = $derived(core.checks.find((row) => row.part === part)?.orientation.load ?? null);
  const applied = $derived(found === null && view.optimized !== null && view.optimized.part === part && view.optimized.revision === core.project?.revision);

  // Who applied or discarded with a button of the panel goes on in the panel.
  let panel = $state<HTMLElement>();
  let had = false;
  $effect(() => {
    const open = found !== null;
    if (had && !open) {
      void tick().then(() => {
        if (document.activeElement === document.body) panel?.focus();
      });
    }
    had = open;
  });

  // Who named the load goes on there once the ways were tried anew.
  let loading = $state(false);
  $effect(() => {
    if (!choice || !loading) return;
    loading = false;
    void tick().then(() => {
      if (document.activeElement === panel) panel?.querySelector('select')?.focus();
    });
  });

  /** The core has the ticks: a box shows what it says, also after a refusal. */
  function keep(event: Event & { currentTarget: HTMLInputElement }, index: number): void {
    const box = event.currentTarget;
    void core.keepChange(index, box.checked).then(() => (box.checked = core.optimize?.kept.includes(index) ?? false));
  }
  /** Names the main load, which is a step of its own, and looks again: other corners are weak then. */
  async function setLoad(axis: string): Promise<void> {
    if (part === null) return;
    const id = part;
    await core.endOptimizing();
    const label = t('edit.load', { part: partName(id), load: loadText(axis) });
    await core.edit('set_orientation', { part: id, load: axis }, label);
    loading = await core.startOptimizing(id);
  }
  function pick(event: Event & { currentTarget: HTMLInputElement }, index: number): void {
    const { form } = event.currentTarget;
    void core.pickWay(index).then(() => {
      const box = form?.elements.namedItem('optimize-way');
      if (box instanceof RadioNodeList && core.optimize) box.value = String(core.optimize.picked);
    });
  }
</script>

{#snippet stopped(why: string)}
  <!-- The core's words, without the code in front, which is the tooltip's. -->
  <span class="reason" title={why}>{plainMessage(why.replace(/^[A-Z_]+: /, ''), part ?? '')}</span>
{/snippet}

<section class="optimize" bind:this={panel} tabindex="-1" aria-label={t('optimize.tabTitle')}>
  {#if part === null}
    <p class="empty">{t(core.parts.length > 0 ? 'prep.whyPickPart' : 'prep.whyNoPart')}</p>
  {:else if found === null}
    <div class="head">
      <h2>{t('optimize.title', { part: partName(part) })}</h2>
      <p>{t('optimize.intro')}</p>
    </div>
    {#if applied}
      <div class="done" role="status">
        <span><Icon name="check" size={14} /> {t('optimize.applied')}</span>
        <ActionButton id="edit.undo" variant="text" />
      </div>
    {/if}
    <ActionButton id={`optimize.start.${part}`} variant="text" tone="primary" />
  {:else}
    <div class="head">
      <h2>{t('optimize.title', { part: partName(part) })}</h2>
      <p>{t('optimize.keeps')}</p>
    </div>
    {#if found.searching}
      <div class="busy"><Working busy text={found.to_try === 0 ? t('optimize.looking') : t('optimize.trying', { number: Math.min(found.tried + 1, found.to_try), count: found.to_try })} /></div>
    {:else if !choice}
      <p class="note" role="status">{t('optimize.failed', { part: partName(part) })} {#if found.stopped}{@render stopped(found.stopped)}{/if}</p>
    {:else}
      {#if good}
        <p class="note good" role="status">
          <strong><Icon name="check" size={14} /> {t('optimize.good', { part: partName(part) })}</strong>
          {#if choice.changes.length > 0}{t('optimize.extras')}{/if}
        </p>
      {/if}
      {#if found.stopped}<p class="note" role="status">{t('optimize.stopped')} {@render stopped(found.stopped)}</p>{/if}

      <form class="card" onsubmit={(event) => event.preventDefault()}>
        <h3>{t('optimize.orientation')}<span class="count">{t('optimize.compared', { count: found.compared })}</span></h3>
        {#each found.choices as one, i (i)}
          <label class="row">
            {#if found.choices.length > 1}
              <input type="radio" name="optimize-way" value={i} checked={found.picked === i} onchange={(event) => pick(event, i)} />
            {/if}
            <span class="text">
              <span class="what">{choiceText(one)}{#if i === found.best && found.choices.length > 1}<span class="best">{t('optimize.best')}</span>{/if}</span>
              <span class="why">{choiceNote(one)}</span>
            </span>
          </label>
        {/each}
      </form>

      <section class="card" aria-label={t('optimize.changes')}>
        <h3>{t('optimize.changes')}{#if choice.changes.length > 0}<span class="count">{t('optimize.kept', { kept: found.kept.length, count: choice.changes.length })}</span>{/if}</h3>
        {#each choice.changes as change, i (`${found.picked}.${i}`)}
          {@const why = changeReason(change)}
          <label class="row">
            <input type="checkbox" checked={found.kept.includes(i)} onchange={(event) => keep(event, i)} />
            <span class="text">
              <span class="what">{fixText(part, change, t)}</span>
              {#if why}<span class="why">{why}</span>{/if}
            </span>
          </label>
        {:else}
          <p class="why">{t('optimize.noChanges')}</p>
        {/each}
        <div class="load">
          <label for="optimize-load">{t('optimize.load')}</label>
          <select id="optimize-load" value={load ?? 'auto'} aria-describedby="optimize-load-why" onchange={(event) => void setLoad(event.currentTarget.value)}>
            {#each ['auto', ...AXES] as axis (axis)}<option value={axis}>{axis === 'auto' ? t('optimize.loadOpen') : loadText(axis)}</option>{/each}
          </select>
          <p class="why" id="optimize-load-why">{t(load === null ? 'optimize.noLoad' : 'optimize.withLoad')}</p>
        </div>
      </section>

      {#if choice.left.length > 0}
        <section class="card" aria-label={t('optimize.leftAlone')}>
          <h3>{t('optimize.leftAlone')}</h3>
          <ul>
            {#each choice.left as one, i (i)}<li>{leftText(part, one)}</li>{/each}
          </ul>
        </section>
      {/if}

      <section class="card" aria-label={t(found.previewing ? 'optimize.beforeAfter' : 'optimize.now')}>
        <h3>{t(found.previewing ? 'optimize.beforeAfter' : 'optimize.now')}</h3>
        <table>
          <thead class="sr"><tr><td></td><th scope="col">{t('optimize.before')}</th>{#if found.previewing}<th scope="col">{t('optimize.after')}</th>{/if}</tr></thead>
          <tbody>
            {#each rows as row (row.id)}
              <tr data-fact={row.id}>
                <th scope="row">{t(row.label)}</th>
                <td>{row.before}</td>
                {#if row.after !== null}<td class={['after', { better: row.better }]}>{row.after}</td>{/if}
              </tr>
            {/each}
          </tbody>
        </table>
        {#if sliced?.sliced}
          <p class="why">{slicedBy(sliced.sliced)}</p>
        {:else if sliced && sliceState(sliced) === 'failed'}
          <p class="why">{whyNotSliced(sliced.not_sliced!)}</p>
        {:else if noSlicer}
          <p class="why">{t('optimize.noSlicer')} <ActionButton id="slicing.settings" variant="text" /></p>
        {/if}
      </section>

      {#if left !== null && left.length > 0}
        <p class="note open" role="status">{t(left.length === 1 ? 'optimize.openOne' : 'optimize.open', { count: left.length })}</p>
      {:else if left !== null && found.previewing && (found.findings?.length ?? 0) > 0}
        <p class="note good" role="status">{t('optimize.clean', { part: partName(part) })}</p>
      {/if}
    {/if}
    <div class="foot">
      <ActionButton id="optimize.discard" variant="text" tone="secondary" />
      {#if choice}<ActionButton id="optimize.apply" variant="text" tone="primary" />{:else if !found.searching}<ActionButton id={`optimize.start.${part}`} variant="text" tone="primary" />{/if}
    </div>
  {/if}
</section>

<style>
  .optimize {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-height: 100%;
  }
  .optimize:focus {
    outline: none;
  }
  .optimize:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 4px;
  }
  .optimize > :global(.btn) {
    align-self: flex-start;
  }
  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .head p {
    margin: 3px 0 0;
    color: var(--muted);
  }
  .empty {
    margin: 0;
    color: var(--muted);
  }
  .card {
    padding: 8px 12px 10px;
    border: 1px solid var(--card-line);
    border-radius: 10px;
    background: var(--card);
    box-shadow: var(--elev-1);
  }
  h3 {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    margin: 0 0 4px;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .count {
    font-weight: 400;
    font-variant-numeric: tabular-nums;
  }
  .row {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 5px 0;
  }
  .row input {
    flex: none;
    margin: 3px 0 0;
    accent-color: var(--accent);
  }
  .text {
    display: flex;
    flex-direction: column;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .what {
    display: block;
    font-weight: 500;
  }
  .best {
    margin-left: 6px;
    padding: 1px 6px;
    border-radius: 8px;
    background: var(--accent-soft);
    font-size: 11px;
    font-weight: 500;
    color: var(--accent);
  }
  .why {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .load {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 10px;
    margin-top: 6px;
    padding-top: 8px;
    border-top: 1px solid var(--divider);
  }
  select {
    padding: 3px 6px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
    font: inherit;
  }
  select:focus-visible {
    outline: 2px solid var(--accent);
  }
  .why :global(.tb) {
    padding: 0;
    font-size: 12px;
    color: var(--accent);
  }
  ul {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin: 0;
    padding: 0 0 0 16px;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  li::first-letter {
    text-transform: uppercase;
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-variant-numeric: tabular-nums;
  }
  tbody th {
    padding: 4px 8px 4px 0;
    text-align: left;
    font-weight: 400;
    color: var(--muted);
  }
  tbody td {
    padding: 4px 0 4px 8px;
    text-align: right;
  }
  .after {
    font-weight: 600;
  }
  .after.better {
    color: var(--ok);
  }
  table + .why {
    padding-top: 4px;
  }
  .note {
    margin: 0;
    padding: 9px 12px;
    border: 1px solid var(--border);
    border-radius: 8px;
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .note strong {
    display: block;
    font-weight: 600;
  }
  .note.good {
    background: var(--ok-soft);
  }
  .note.open {
    background: var(--warn-soft);
  }
  .reason {
    display: block;
    color: var(--muted);
  }
  .done {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 6px 6px 12px;
    border-radius: 8px;
    background: var(--ok-soft);
  }
  /* The decision stays in sight below a long list. */
  .foot {
    position: sticky;
    /* Over the panel's own padding, or the list shows below it. */
    bottom: -12px;
    display: flex;
    gap: 8px;
    margin: auto -14px -12px;
    padding: 10px 14px 12px;
    background: var(--well);
  }
  .foot :global(.btn) {
    flex: 1;
    min-height: 34px;
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
