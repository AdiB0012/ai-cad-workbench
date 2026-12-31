<script lang="ts">
  // The form of a gear pair, in the panel of the Design tool bar's Gear
  // button (F-410; docs/architecture.md, "Design tool bar"). The user picks
  // two gears, and which pinions the motor's slots should take. The core
  // answers how far apart the axes stand while the user is still choosing;
  // "Add" writes the numbers as parameters, with the call the AI makes too
  // (F-902, AC-23). A refusal shows here and the form stays open.
  import { getContext, onMount, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { EditResult } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { Coalescer } from '../lib/edit/coalesce';
  import { mm } from '../lib/fits';
  import { firstPair, freePairName, gearsOf, pairCall, pairSizes, type GearOf, type PairTyped } from '../lib/gears';
  import { locale, t, type MessageKey } from '../lib/i18n/index.svelte';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { featureName, partName } from '../lib/names.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import Notice from './Notice.svelte';
  import Working from './Working.svelte';

  let { locked = null, onclose }: { /** Why the core takes no change now, if so. */ locked?: MessageKey | null; onclose: () => void } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');

  const gears = $derived(gearsOf(core.parts));
  /** What the user picked or typed. Every other field holds what the form starts with. */
  let typed = $state.raw<Partial<PairTyped>>({});
  const start = untrack(() => freePairName(core.parameters));
  const values = $derived<PairTyped>({ pinion: '', gear: '', name: start, from: '', to: '', play: '', ...firstPair(gears), ...typed });
  const call = $derived(pairCall(gears, values));
  const key = $derived(JSON.stringify(call));

  /** The form is gone, such as after a change of mode: a late answer shows nowhere. */
  let gone = false;
  /** The core's newest answer and the call it is about, or `null` for its result when the call did not reach the tool. */
  let answer = $state.raw<{ key: string; result: EditResult | null } | null>(null);
  const shown = $derived(answer && answer.key === key ? answer : null);
  /** The numbers. Those before the last keystroke stay, paler, until the core answers for it. */
  const sizes = $derived(call !== null && answer?.result?.ok ? pairSizes(answer.result.measure) : null);
  let frame = $state<HTMLElement>();

  const live = new Coalescer<string>(async (asked) => {
    const made = await core.previewAll([JSON.parse(asked)]);
    if (gone || menu.sending) return;
    answer = made && { key: asked, result: made.result };
  });
  $effect(() => {
    // The numbers follow the fields, and the model below them.
    void core.project?.revision;
    const asked = call !== null && locked === null && !menu.sending ? key : null;
    untrack(() => (asked === null ? live.drop() : live.push(asked)));
  });

  function set(field: keyof PairTyped, value: string): void {
    typed = { ...typed, [field]: value };
  }

  /** A gear as the lists name it, such as "Spur (48P 80T)". Its part's name tells two gears of one name apart. */
  function nameOf({ part, id, size }: GearOf): string {
    const name = t('gears.one', { feature: featureName(part, id), part: partName(part) });
    return size === '' ? name : `${name} (${size})`;
  }

  const lengthOf = (value: number | undefined) => (value === undefined ? '–' : `${mm(value)} mm`);
  const plain = (value: number) => new Intl.NumberFormat(locale(), { maximumFractionDigits: 2 }).format(value);

  export function cancel(): void {
    if (!menu.sending) onclose();
  }

  const canAdd = $derived(call !== null && !menu.sending && locked === null && shown?.result?.ok !== false);

  async function apply(): Promise<void> {
    if (!canAdd || !call) return;
    const sent = key;
    menu.sending = true;
    live.drop();
    const result = await core.edit(call.tool, call.input, t('tool.gear_mesh'));
    menu.sending = false;
    if (gone) return;
    if (result?.ok) onclose();
    else answer = { key: sent, result };
  }

  $effect.pre(() => {
    const removes = [
      actions.register({ id: 'gears.apply', label: () => 'form.add', palette: false, enabled: () => canAdd, why: () => locked, run: () => void apply() }),
      actions.register({ id: 'gears.cancel', label: () => 'form.cancel', palette: false, enabled: () => !menu.sending, run: cancel }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  onMount(() => {
    void tick().then(() => frame?.querySelector<HTMLSelectElement>('select')?.focus());
    return () => {
      gone = true;
      live.drop();
    };
  });

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing && event.target instanceof HTMLInputElement) {
      event.preventDefault();
      actions.run('gears.apply');
    }
  }
</script>

{#snippet choice(field: 'pinion' | 'gear')}
  <div class="field long">
    <label for={`gears-${field}`}>{t(`gears.${field}`)}</label>
    <select id={`gears-${field}`} value={values[field]} onchange={(event) => set(field, event.currentTarget.value)}>
      {#if values[field] === ''}<option value="">{t('form.choose')}</option>{/if}
      {#each gears as gear (gear.key)}<option value={gear.key}>{nameOf(gear)}</option>{/each}
    </select>
  </div>
{/snippet}

{#snippet number(field: 'from' | 'to' | 'play', name: string, hint: string)}
  <input
    id={`gears-${field}`}
    type="text"
    inputmode="decimal"
    spellcheck="false"
    autocomplete="off"
    aria-label={name}
    aria-describedby={hint}
    value={values[field]}
    oninput={(event) => set(field, event.currentTarget.value)}
  />
{/snippet}

{#if gears.length < 2}
  <p class="hint wide" role="status">{t('gears.none')}</p>
{:else}
  <!-- Enter in a field sends the form, as its button does. -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="fields" bind:this={frame} {onkeydown}>
    <p class="hint wide">{t('gears.about')}</p>
    {@render choice('pinion')}
    {@render choice('gear')}
    <div class="field" role="group" aria-label={t('gears.pinions')}>
      <span class="name">{t('gears.pinions')}<span class="optional">{t('form.optional')}</span></span>
      <div class="value">
        {@render number('from', t('gears.from'), 'gears-pinions-hint')}
        <span class="unit">{t('gears.range')}</span>
        {@render number('to', t('gears.to'), 'gears-pinions-hint')}
      </div>
      <p class="hint" id="gears-pinions-hint">{t('gears.pinionsHint')}</p>
    </div>
    <dl class:old={sizes !== null && !shown} aria-label={t('gears.numbers')}>
      <div><dt>{t('gears.centre')}</dt><dd>{lengthOf(sizes?.centre_mm)}</dd></div>
      <div><dt>{t('gears.slot')}</dt><dd>{lengthOf(sizes?.slot_length_mm)}</dd></div>
      <div><dt>{t('gears.play')}</dt><dd>{lengthOf(sizes?.backlash_mm)}</dd></div>
      <div><dt>{t('gears.ratio')}</dt><dd>{sizes ? `${plain(sizes.ratio)} : 1` : '–'}</dd></div>
      <div><dt>{t('gears.contact')}</dt><dd>{sizes ? t('gears.contactOf', { ratio: plain(sizes.contact_ratio) }) : '–'}</dd></div>
    </dl>
    <div class="field">
      <label for="gears-play">{t('gears.play')}<span class="optional">{t('form.optional')}</span></label>
      <div class="value">{@render number('play', t('gears.play'), 'gears-play-hint')}<span class="unit">mm</span></div>
      <p class="hint" id="gears-play-hint">{t('gears.playHint')}</p>
    </div>
    <div class="field">
      <label for="gears-name">{t('field.id')}</label>
      <input
        id="gears-name"
        type="text"
        spellcheck="false"
        autocomplete="off"
        aria-describedby="gears-name-hint"
        value={values.name}
        oninput={(event) => set('name', event.currentTarget.value)}
      />
      <p class="hint" id="gears-name-hint">{t('gears.nameHint', { name: `${values.name.trim() || start}_centre` })}</p>
    </div>
  </div>
{/if}
<!-- What the core says of the pair stays in sight with the buttons, however far the fields scroll. -->
<div class="choices">
  <div class="answer">
    {#if shown?.result}<EditResultLine result={shown.result} />{/if}
    {#if shown && !shown.result && core.failure}<Notice failure={core.failure} dismiss={false} />{/if}
    {#if locked}<p class="hint wide" role="status">{t(locked)}</p>{/if}
  </div>
  <div class="buttons">
    <Working busy={menu.sending} />
    <ActionButton id="gears.cancel" variant="text" tone="secondary" />
    <ActionButton id="gears.apply" variant="text" tone="primary" />
  </div>
</div>

<style>
  .fields {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .field {
    display: grid;
    grid-template-columns: var(--label, 84px) minmax(0, 1fr);
    align-items: center;
    gap: 2px 10px;
    min-width: 0;
  }
  /* A gear has a long name, so its list takes the whole width. */
  .field.long {
    grid-template-columns: minmax(0, 1fr);
  }
  label,
  .name,
  dt {
    color: var(--muted);
  }
  .optional {
    display: block;
    font-size: 11px;
  }
  .value {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  input,
  select {
    flex: 1;
    min-width: 0;
    box-sizing: border-box;
    font: inherit;
    padding: 4px 8px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
  .unit {
    color: var(--muted);
    font-size: 12px;
  }
  .hint {
    grid-column: 2;
    margin: 0;
    font-size: 11px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .hint.wide {
    font-size: 12px;
  }
  dl {
    margin: 0;
    padding: 8px 10px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    border: 1px solid var(--card-line);
    border-radius: 6px;
    background: var(--card);
  }
  dl.old {
    opacity: 0.55;
  }
  dl div {
    display: flex;
    justify-content: space-between;
    gap: 10px;
  }
  dd {
    margin: 0;
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .choices {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  /* Room for a line, so the first answer moves nothing. */
  .answer {
    min-height: 19px;
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
  .buttons :global(.btn) {
    min-height: 32px;
    padding: 5px 14px;
  }
</style>
