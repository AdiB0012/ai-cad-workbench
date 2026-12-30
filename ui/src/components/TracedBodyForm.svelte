<script lang="ts">
  // The form that lays a smooth body along the lines traced in a part
  // (F-101, F-700; docs/architecture.md, "Files brought in"). The lines give
  // every size; the user says what shape its sections have, names the places
  // where that changes, and how thick the wall is. The view shows the body
  // over the blueprints, with the largest distance from the lines.
  import { getContext, onMount, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { lengthIn, type Opening } from '../lib/menu/body-over';
  import { Draft } from '../lib/menu/draft.svelte';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { bodyCall, bodyLines, edgeName, hasOutline, isFlat, isHollow, isUnfinished, missingEdges, nearTexts, openingsOf, placedAt, sectionMarks, SHAPES, startBody, tracesOf, type BodyValues, type SectionValues, type Shape } from '../lib/menu/trace';
  import { featureName, partName, readable } from '../lib/names.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';
  import ToolAnswer from './ToolAnswer.svelte';
  import ToolField from './ToolField.svelte';
  import ToolPanel from './ToolPanel.svelte';

  let { part }: { part: string } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');

  let typed = $state.raw<Partial<BodyValues>>({});
  let frame = $state<HTMLElement>();
  let foot = $state(0);
  /** The section the user worked on last: a click on a drawing is for it. */
  let current = $state(0);

  const reason = untrack(() => t('trace.reason'));
  const features = $derived(core.parts.find((p) => p.id === part)?.features ?? []);
  const traces = $derived(tracesOf(core.imports.traces, part));
  const values = $derived(startBody(typed, traces, features, reason));
  const call = $derived(bodyCall(values, part, traces, core.parameters.map((p) => p.name)));
  const draft = new Draft(core, menu, () => call && [call]);
  const openings = $derived(openingsOf(values, traces));
  const flat = $derived(isFlat(values, traces));
  const outlined = $derived(hasOutline(values, traces));
  const missing = $derived(missingEdges(values, traces));
  const unfinished = $derived(values.sections.some(isUnfinished));
  const near = $derived(draft.shown?.result?.ok ? nearTexts(menu.draft?.traces ?? [], part, values.id.trim()) : []);

  function set(change: Partial<BodyValues>): void {
    typed = { ...typed, ...change };
  }

  function follow(line: string, on: boolean): void {
    set({ lines: traces.map((one) => one.feature).filter((one) => (one === line ? on : values.lines.includes(one))), open: null });
  }

  function open(opening: Opening, on: boolean): void {
    set({ open: openings.filter((one) => (one.opening === opening ? on : one.ticked)).map((one) => one.opening) });
  }

  function setSection(i: number, change: Partial<SectionValues>): void {
    set({ sections: values.sections.map((section, n) => (n === i ? { ...section, ...change } : section)) });
  }

  function addSection(): void {
    set({ sections: [...values.sections, { name: '', at_mm: '', shape: '' }] });
    current = values.sections.length - 1;
    void tick().then(() => frame?.querySelector<HTMLElement>('.section:last-of-type input')?.focus());
  }

  function removeSection(i: number): void {
    set({ sections: values.sections.filter((_, n) => n !== i) });
    current = Math.max(values.sections.length - 1, 0);
  }

  $effect(() => {
    const marks = sectionMarks(values, traces);
    menu.placing = values.sections.length === 0 ? null : { marks, onpoint: (at) => setSection(current, { at_mm: placedAt(at, values, traces) ?? '' }) };
    return () => (menu.placing = null);
  });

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
      actions.register({ id: 'traced.apply', label: () => 'form.add', palette: false, enabled: () => draft.ready && !unfinished, run: () => void apply() }),
      actions.register({ id: 'traced.cancel', label: () => 'form.cancel', palette: false, enabled: () => !menu.sending, run: cancel }),
      actions.register({
        id: 'traced.section',
        label: () => 'trace.addSection',
        title: () => 'trace.addSectionTitle',
        palette: false,
        run: addSection,
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  onMount(() => frame?.querySelector<HTMLElement>('select')?.focus());

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing && event.target instanceof HTMLInputElement && event.target.type === 'text') {
      event.preventDefault();
      actions.run('traced.apply');
    }
  }
</script>

{#snippet length(field: 'flat_at_mm' | 'from_mm' | 'to_mm', optional = true, hint = '')}
  {@const wrong = lengthIn(values[field]) === undefined}
  <ToolField name={t(`field.${field}`)} control={`traced-${field}`} {optional} unit="mm" now={wrong} hint={wrong ? t('over.number') : hint}>
    <input id={`traced-${field}`} type="text" inputmode="decimal" spellcheck="false" autocomplete="off" value={values[field]} oninput={(event) => set({ [field]: event.currentTarget.value })} />
  </ToolField>
{/snippet}

{#snippet box(name: string, checked: boolean, change: (on: boolean) => void)}
  <label class="tick">
    <input type="checkbox" {checked} onchange={(event) => change(event.currentTarget.checked)} />
    <span>{name}</span>
  </label>
{/snippet}

{#snippet shapes(own: string)}
  <option value="">{own}</option>
  {#each SHAPES as shape (shape)}<option value={shape}>{t(`trace.shape.${shape}`)}</option>{/each}
{/snippet}

<ToolPanel title={t('trace.bodyTitle')} oncancel={cancel}>
  <p class="about">{t('trace.bodyAbout', { part: partName(part) })}</p>
  <!-- Enter in a field adds the body, as the button does. -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="fields" bind:this={frame} style:--foot="{foot}px" {onkeydown}>
    <ToolField name={t('trace.lines')} now hint={missing.length > 0 ? t(`refused.no_line.${missing[0]!}`) : ''}>
      <div class="ticks">
        {#each traces as line (line.feature)}
          {@render box(featureName(part, line.feature), values.lines.includes(line.feature), (on) => follow(line.feature, on))}
        {/each}
      </div>
    </ToolField>
    {#if flat}{@render length('flat_at_mm', false, t('trace.flatHint'))}{/if}
    <ToolField name={t('field.shape')} control="traced-shape">
      <select id="traced-shape" value={values.shape} onchange={(event) => set({ shape: event.currentTarget.value as Shape | '' })}>
        {#if outlined}
          {@render shapes(t('trace.shape.traced'))}
        {:else}
          <!-- Without a front view the body is soft by itself. -->
          <option value="round">{t('trace.shape.round')}</option>
          <option value="">{t('trace.shape.soft')}</option>
          <option value="boxy">{t('trace.shape.boxy')}</option>
        {/if}
      </select>
    </ToolField>
    <ToolField name={t('field.thickness_mm')} control="traced-wall_mm" optional unit="mm" hint={t('over.wallHint')}>
      <input id="traced-wall_mm" type="text" inputmode="decimal" spellcheck="false" autocomplete="off" title={t('form.quantityTitle')} value={values.wall_mm} oninput={(event) => set({ wall_mm: event.currentTarget.value })} />
    </ToolField>
    {#if isHollow(values)}
      <ToolField name={t('over.openings')} now hint={openings.some(({ ticked }) => ticked) ? '' : t('over.openHint')}>
        <div class="ticks">
          {#each openings as { opening, ticked } (opening)}
            {@render box(t(`over.opening.${opening}`), ticked, (on) => open(opening, on))}
          {/each}
        </div>
      </ToolField>
    {/if}
    <div class="group" role="group" aria-label={t('field.sections')}>
      <p class="about">{t('trace.sectionsAbout')}</p>
      {#each values.sections as section, i (i)}
        <div class="section" class:current={i === current && values.sections.length > 1} onfocusin={() => (current = i)}>
          <input type="text" class="name" spellcheck="false" autocomplete="off" placeholder={t('trace.sectionSuch')} aria-label={t('trace.sectionName', { n: i + 1 })} value={section.name} oninput={(event) => setSection(i, { name: event.currentTarget.value })} />
          <input type="text" class="at" inputmode="decimal" spellcheck="false" autocomplete="off" placeholder="mm" aria-label={t('trace.sectionAt', { n: i + 1 })} value={section.at_mm} oninput={(event) => setSection(i, { at_mm: event.currentTarget.value })} />
          <select aria-label={t('trace.sectionShape', { n: i + 1 })} value={section.shape} onchange={(event) => setSection(i, { shape: event.currentTarget.value as Shape | '' })}>{@render shapes(t('trace.shape.own'))}</select>
          <button type="button" class="ib" title={t('trace.removeSection', { n: i + 1 })} aria-label={t('trace.removeSection', { n: i + 1 })} onclick={() => removeSection(i)}>
            <Icon name="close" size={12} />
          </button>
        </div>
      {/each}
      {#if values.sections.length > 0}<p class="about">{t(unfinished ? 'trace.sectionNeeds' : 'trace.sectionPlace')}</p>{/if}
      <ActionButton id="traced.section" variant="text" />
    </div>
    <details>
      <summary>{t('over.more')}</summary>
      <div class="fields">
        {@render length('from_mm')}
        {@render length('to_mm')}
        {#each [['id', values.id], ['intent', values.intent]] as const as [field, value] (field)}
          <ToolField name={t(`field.${field}`)} control={`traced-${field}`}>
            <input id={`traced-${field}`} type="text" spellcheck={field === 'intent'} autocomplete="off" {value} oninput={(event) => set({ [field]: event.currentTarget.value })} />
          </ToolField>
        {/each}
      </div>
    </details>
  </div>
  <ToolAnswer {draft} of="traced" bind:height={foot}>
    {#if draft.shown?.result}
      {#each bodyLines(draft.shown.result) as line (line)}<p class="note" role="status">{line}</p>{/each}
    {/if}
    {#if near.length > 0}
      <p class="about">{t('trace.near')}</p>
      <ul class="near" aria-label={t('trace.near')}>
        {#each near as { line, text } (line.feature)}<li><span>{t(edgeName(line.edge))}</span><span>{text}</span></li>{/each}
      </ul>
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
    align-items: stretch;
    padding-block: 8px;
    border-block: 1px solid var(--divider);
  }
  .group :global(.tb) {
    align-self: flex-start;
  }
  .about,
  .note {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .note {
    color: var(--text);
  }
  .section {
    display: grid;
    grid-template-columns: 72px minmax(0, 1fr) 20px;
    align-items: center;
    gap: 4px;
  }
  .section .name {
    grid-column: span 2;
  }
  .section .ib {
    grid-area: 1 / 3;
  }
  .section.current {
    box-shadow: -6px 0 0 -4px var(--accent);
  }
  .near {
    list-style: none;
    margin: 0;
    padding: 0;
    font-size: 12px;
  }
  .near li {
    display: flex;
    justify-content: space-between;
    gap: 8px;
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
