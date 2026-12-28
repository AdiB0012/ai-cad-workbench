<script lang="ts">
  // The form that lays a smooth, hollow body of the user's own over an
  // imported model (F-704, F-101; docs/architecture.md, "Files brought in").
  // The core measures the model, so a large one takes a while: the user asks
  // for the preview, which shows the body as a ghost and says how near it
  // stays to the model. "Add" makes the same call as the AI (AC-23).
  import { getContext, onMount, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { FeatureView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';
  import { ALONG, isFlat, isHollow, lengthIn, openingsOf, overCall, overLines, startOver, type LengthField, type Opening, type OverValues } from '../lib/menu/body-over';
  import { Draft } from '../lib/menu/draft.svelte';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { featureName, partName, readable } from '../lib/names.svelte';
  import ToolAnswer from './ToolAnswer.svelte';
  import ToolField from './ToolField.svelte';
  import ToolPanel from './ToolPanel.svelte';

  let { part, model }: { part: string; model: FeatureView } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');

  let typed = $state.raw<Partial<OverValues>>({});
  let frame = $state<HTMLElement>();
  let foot = $state(0);

  const reason = untrack(() => t('over.reason'));
  const features = $derived(core.parts.find((p) => p.id === part)?.features ?? []);
  const values = $derived(startOver(typed, model, features, reason));
  const call = $derived(overCall(values, part, model.id, core.parameters.map((p) => p.name)));
  const draft = new Draft(core, menu, () => call && [call], undefined, true);
  const openings = $derived(openingsOf(values));

  function set(change: Partial<OverValues>): void {
    typed = { ...typed, ...change };
  }

  function open(opening: Opening, on: boolean): void {
    set({ open: openings.filter((one) => (one.opening === opening ? on : one.ticked)).map((one) => one.opening) });
  }

  function cancel(): void {
    if (!menu.sending) menu.bar = null;
  }

  async function apply(): Promise<void> {
    const id = values.id.trim();
    if (!(await draft.send(t('edit.add', { feature: `${partName(part)} · ${readable(id)}` })))) return;
    core.select(part, id);
    menu.bar = null;
  }

  $effect.pre(() => {
    const removes = [
      actions.register({ id: 'over.apply', label: () => 'form.add', palette: false, enabled: () => draft.ready, run: () => void apply() }),
      actions.register({ id: 'over.look', label: () => 'over.look', title: () => 'over.lookTitle', palette: false, enabled: () => draft.ready && !draft.looking, run: () => draft.look() }),
      actions.register({ id: 'over.cancel', label: () => 'form.cancel', palette: false, enabled: () => !menu.sending, run: cancel }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  onMount(() => frame?.querySelector<HTMLElement>('input')?.focus());

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing && event.target instanceof HTMLInputElement && event.target.type === 'text') {
      event.preventDefault();
      actions.run('over.look');
    }
  }
</script>

{#snippet text(field: 'wall_mm' | LengthField, title: MessageKey | null = null)}
  <input
    id={`over-${field}`}
    type="text"
    inputmode="decimal"
    spellcheck="false"
    autocomplete="off"
    title={title === null ? undefined : t(title)}
    value={values[field]}
    oninput={(event) => set({ [field]: event.currentTarget.value })}
  />
{/snippet}

{#snippet length(field: LengthField, optional = true, hint = '')}
  {@const wrong = lengthIn(values[field]) === undefined}
  <ToolField name={t(`field.${field}`)} control={`over-${field}`} {optional} unit="mm" now={wrong} hint={wrong ? t('over.number') : hint}>
    {@render text(field)}
  </ToolField>
{/snippet}

{#snippet tick(name: string, checked: boolean, change: (on: boolean) => void)}
  <label class="tick">
    <input type="checkbox" {checked} onchange={(event) => change(event.currentTarget.checked)} />
    <span>{name}</span>
  </label>
{/snippet}

<ToolPanel title={t('over.title')} oncancel={cancel}>
  <p class="about">{t('over.about', { model: featureName(part, model.id) })}</p>
  <!-- Enter in a field asks for the preview: adding the body is a step of its own. -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="fields" bind:this={frame} style:--foot="{foot}px" {onkeydown}>
    <ToolField name={t('field.thickness_mm')} control="over-wall_mm" optional unit="mm" hint={t('over.wallHint')}>{@render text('wall_mm', 'form.quantityTitle')}</ToolField>
    {#if values.along !== 'Z'}
      <ToolField name={t('over.under')} control="over-under">
        <select id="over-under" value={values.under} onchange={(event) => set({ under: event.currentTarget.value as OverValues['under'], open: null })}>
          <option value="flat">{t('over.under.flat')}</option>
          <option value="model">{t('over.under.model')}</option>
        </select>
      </ToolField>
    {/if}
    {#if isFlat(values)}{@render length('flat_at_mm', false, t('over.flatHint'))}{/if}
    {#if isHollow(values)}
      <ToolField name={t('over.openings')} now hint={openings.some(({ ticked }) => ticked) ? '' : t('over.openHint')}>
        <div class="ticks">
          {#each openings as { opening, ticked } (opening)}
            {@render tick(t(`over.opening.${opening}`), ticked, (on) => open(opening, on))}
          {/each}
        </div>
      </ToolField>
    {/if}
    <details>
      <summary>{t('over.more')}</summary>
      <div class="fields">
        <ToolField name={t('property.along')} control="over-along">
          <select id="over-along" value={values.along} onchange={(event) => set({ along: event.currentTarget.value as OverValues['along'], open: null })}>
            {#each ALONG as axis (axis)}<option value={axis}>{axis === '' ? t('over.longest') : axis}</option>{/each}
          </select>
        </ToolField>
        {@render length('from_mm')}
        {@render length('to_mm')}
        {@render length('every_mm')}
        {@render length('detail_mm', true, t('over.detailHint'))}
        {@render tick(t('property.mirrored'), values.mirrored, (mirrored) => set({ mirrored }))}
        {#if isFlat(values)}{@render tick(t('property.undercuts'), values.undercuts, (undercuts) => set({ undercuts }))}{/if}
      </div>
    </details>
    <div class="group">
      {#each [['id', values.id], ['intent', values.intent]] as const as [field, value] (field)}
        <ToolField name={t(`field.${field}`)} control={`over-${field}`}>
          <input id={`over-${field}`} type="text" spellcheck={field === 'intent'} autocomplete="off" {value} oninput={(event) => set({ [field]: event.currentTarget.value })} />
        </ToolField>
      {/each}
    </div>
  </div>
  <ToolAnswer {draft} of="over" working={t('over.working')} bind:height={foot}>
    {#if draft.shown?.result}
      {#each overLines(draft.shown.result) as line (line)}<p class="line" role="status">{line}</p>{/each}
    {/if}
  </ToolAnswer>
</ToolPanel>

<style>
  .fields,
  .group {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .group {
    padding-top: 8px;
    border-top: 1px solid var(--divider);
  }
  .about,
  .line {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .line {
    color: var(--text);
  }
  .ticks {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .tick {
    display: flex;
    align-items: flex-start;
    gap: 6px;
  }
  summary {
    color: var(--muted);
    cursor: default;
  }
  details[open] summary {
    margin-bottom: 8px;
  }
</style>
