<script lang="ts">
  // The form for an image on a plane (F-700, F-704, F-103;
  // docs/architecture.md, "Files brought in"). The image shows at some size
  // first, seen straight on. The user clicks two points on it and types how
  // far apart they are, on the real thing or on the model, and the core
  // works out how large it is. The same form changes a blueprint there is.
  import { getContext, onMount, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { BlueprintView, PickedFile } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';
  import { readable } from '../lib/names.svelte';
  import { Draft } from '../lib/menu/draft.svelte';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { asText, axesOf, blueprintCalls, pointIn, scaleHint, scaleIsShared, SHOWN_FROM, startBlueprint, tooNear, UNIT_NAMES, type BlueprintValues, type ShownFrom, type Unit } from '../lib/menu/imports';
  import { partId } from '../lib/menu/shapes';
  import { sizeText } from '../lib/references';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';
  import OriginFields from './OriginFields.svelte';
  import ToolAnswer from './ToolAnswer.svelte';
  import ToolField from './ToolField.svelte';
  import ToolPanel from './ToolPanel.svelte';

  let {
    laid,
    picked,
  }: {
    /** The blueprint to change, or `null` for the image `picked`. */
    laid: BlueprintView | null;
    picked: (PickedFile & { size_px: [number, number] }) | null;
  } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');

  /** The image, as the user picked it or as the project knows it. */
  const image = untrack(() => {
    const known = core.imports.files.find((file) => file.file === laid?.blueprint.file);
    return picked ?? { file: known?.file ?? '', name: known?.name ?? '', bytes: known?.bytes ?? 0, size_px: known?.size_px ?? ([1, 1] as [number, number]) };
  });
  let held = $state.raw<BlueprintValues>(untrack(() => startBlueprint(laid, image.file, core.imports)));
  /** The scale typed here, while nothing else goes by it. */
  let scale = $state<string | null>(null);
  const shared = $derived(scaleIsShared(core.imports, core.parts, laid?.id));
  /** The scale is the project's as it is now: it may change while the form is open. */
  const values = $derived<BlueprintValues>({ ...held, one_to: shared || scale === null ? asText(core.imports.one_to) : scale });
  /** The point the next click on the image sets, or `null` for none. */
  let next = $state<'one' | 'other' | null>(untrack(() => (laid === null ? 'one' : null)));
  let frame = $state<HTMLElement>();
  let foot = $state(0);

  const points = $derived<[[number, number] | null, [number, number] | null]>([pointIn(values.one, image.size_px), pointIn(values.other, image.size_px)]);
  const near = $derived(tooNear(...points));
  /** A new blueprint takes no other one's place. */
  const taken = $derived(laid === null && core.imports.blueprints.some((b) => b.id === partId(values.name)));
  const made = $derived(blueprintCalls(values, image, core.imports));
  const draft = new Draft(core, menu, () => made?.calls ?? null);
  /** One that is locked stays where it is until the user unlocks it. */
  const fixed = $derived(laid !== null && values.locked);
  const ready = $derived(draft.ready && made?.sized === true && !taken);

  /** How large the image is on the model, as the core worked it out. */
  const size = $derived.by(() => {
    const { result } = draft.shown ?? {};
    return made?.sized && result?.ok && Array.isArray(result.measure.size_mm) ? sizeText(result.measure.size_mm.map(Number)) : null;
  });

  function set(change: Partial<BlueprintValues>): void {
    held = { ...held, ...change };
  }

  const label = { one: 'blueprint.one', other: 'blueprint.other' } as const satisfies Record<string, MessageKey>;

  /** Takes the point the user clicked, and asks for the one that is missing, then for the distance. */
  function take(px: [number, number]): void {
    if (next === null) return;
    const was = next;
    set({ [was]: px.map((v) => asText(Math.round(v * 10) / 10)) });
    const other = was === 'one' ? 'other' : 'one';
    next = pointIn(values[other], image.size_px) === null ? other : null;
    if (next === null) frame?.querySelector<HTMLInputElement>('#blueprint-apart')?.focus();
  }

  // The viewport marks the points on the image, and says where the user clicked.
  $effect(() => {
    menu.laying = { id: made?.id ?? '', file: image.file, size_px: image.size_px, from: values.from, points, onpoint: next !== null && !fixed ? take : null };
  });

  function cancel(): void {
    if (!menu.sending) menu.bar = null;
  }

  async function apply(): Promise<void> {
    if (!ready || !made) return;
    if (await draft.send(t(laid === null ? 'edit.blueprint.add' : 'edit.blueprint.change', { name: readable(made.id) }))) menu.bar = null;
  }

  $effect.pre(() => {
    const removes = [
      actions.register({ id: 'design.import.apply', label: () => (laid === null ? 'form.add' : 'form.apply'), palette: false, enabled: () => ready, run: () => void apply() }),
      actions.register({ id: 'design.import.cancel', label: () => 'form.cancel', palette: false, enabled: () => !menu.sending, run: cancel }),
      ...(['one', 'other'] as const).map((which) =>
        actions.register({
          id: `blueprint.point.${which}`,
          label: () => 'blueprint.click',
          palette: false,
          params: () => ({ point: t(label[which]) }),
          enabled: () => !fixed,
          pressed: () => next === which,
          run: () => (next = next === which ? null : which),
        }),
      ),
    ];
    return () => removes.forEach((remove) => remove());
  });

  onMount(() => {
    frame?.querySelector<HTMLElement>('select')?.focus();
    return () => (menu.laying = null);
  });

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing && event.target instanceof HTMLInputElement) {
      event.preventDefault();
      actions.run('design.import.apply');
    }
  }

  /** What to do next, while the image is not at its size yet. */
  const todo = $derived.by((): MessageKey | null => {
    if (near) return 'blueprint.near';
    if (points[0] === null) return 'blueprint.clickOne';
    if (points[1] === null) return 'blueprint.clickOther';
    return made?.sized ? null : 'blueprint.typeApart';
  });
</script>

{#snippet number(id: string, value: string, change: (text: string) => void, aria: string | undefined = undefined, off = fixed)}
  <input {id} type="text" inputmode="decimal" spellcheck="false" autocomplete="off" aria-label={aria} disabled={off} {value} oninput={(event) => change(event.currentTarget.value)} />
{/snippet}

{#snippet lock()}
  <label class="tick">
    <input type="checkbox" checked={values.locked} onchange={(event) => set({ locked: event.currentTarget.checked })} />
    <span>{t('blueprint.locked')}</span>
  </label>
{/snippet}

<ToolPanel title={t(laid === null ? 'blueprint.title' : 'blueprint.change')} oncancel={cancel}>
  <div class="file">
    <strong>{image.name}</strong>
    <span>{t('blueprint.pixels', { wide: image.size_px[0], high: image.size_px[1] })}</span>
    {#if laid === null}<ActionButton id="import.pick" variant="text" tone="secondary" />{/if}
  </div>
  <!-- Enter in a field sends the form, as its button does. -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="fields" bind:this={frame} style:--foot="{foot}px" {onkeydown}>
    <!-- One that is locked says so before the fields it keeps as they are. -->
    {#if laid !== null}{@render lock()}{/if}
    <ToolField name={t('blueprint.from')} control="blueprint-from">
      <select id="blueprint-from" value={values.from} disabled={fixed} onchange={(event) => set({ from: event.currentTarget.value as ShownFrom })}>
        {#each SHOWN_FROM as from (from)}<option value={from}>{t(`viewport.view.${from}`)}</option>{/each}
      </select>
    </ToolField>
    <div class="group">
      {#each ['one', 'other'] as const as which (which)}
        <ToolField name={t(label[which])} unit="px">
          {#each ['X', 'Y'] as axis, i (axis)}
            {@render number(`blueprint-${which}-${axis}`, values[which][i]!, (text) => set({ [which]: i === 0 ? [text, values[which][1]] : [values[which][0], text] }), t('form.axis', { field: t(label[which]), axis }))}
          {/each}
          <ActionButton id={`blueprint.point.${which}`}><Icon name="select" size={14} /></ActionButton>
        </ToolField>
      {/each}
      <ToolField name={t('blueprint.apart')} control="blueprint-apart">
        {@render number('blueprint-apart', values.apart, (text) => set({ apart: text }))}
        <select class="unit" aria-label={t('blueprint.unit')} value={values.unit} disabled={fixed} onchange={(event) => set({ unit: event.currentTarget.value as Unit })}>
          {#each UNIT_NAMES as unit (unit)}<option value={unit}>{t(`blueprint.unit.${unit}`)}</option>{/each}
        </select>
      </ToolField>
      <ToolField name={t('blueprint.on')} control="blueprint-on">
        <select id="blueprint-on" value={values.full_size ? 'real' : 'model'} disabled={fixed} onchange={(event) => set({ full_size: event.currentTarget.value === 'real' })}>
          <option value="real">{t('blueprint.on.real')}</option>
          <option value="model">{t('blueprint.on.model')}</option>
        </select>
      </ToolField>
      {#if values.full_size}
        <ToolField name={t('import.scale')} control="blueprint-scale" hint={shared ? t('import.scaleShared') : scaleHint(values.one_to)}>
          <span class="lead">1 :</span>
          {#if shared}<span class="num">{values.one_to}</span>{:else}{@render number('blueprint-scale', values.one_to, (text) => (scale = text))}{/if}
        </ToolField>
      {/if}
      <p class="now" role="status">{#if todo}{t(todo)}{:else if size}{t('blueprint.sizeNow', { size })}{/if}</p>
    </div>
    <div class="group">
      <ToolField name={t('blueprint.at')} unit="mm" hint={t('blueprint.atHint')}>
        {#each axesOf(values.from) as axis, i (axis)}
          {@render number(`blueprint-at-${i}`, values.at_mm[i]!, (text) => set({ at_mm: i === 0 ? [text, values.at_mm[1]] : [values.at_mm[0], text] }), t('form.axis', { field: t('blueprint.at'), axis }))}
        {/each}
      </ToolField>
      <ToolField name={t('field.plane.offset_mm')} control="blueprint-offset" unit="mm">{@render number('blueprint-offset', values.offset_mm, (text) => set({ offset_mm: text }))}</ToolField>
      <ToolField name={t('import.turn')} control="blueprint-turn" unit="°">{@render number('blueprint-turn', values.turn_deg, (text) => set({ turn_deg: text }))}</ToolField>
      <ToolField name={t('blueprint.opacity')} control="blueprint-opacity" unit={t('blueprint.percent', { value: values.opacity_pct })}>
        <input id="blueprint-opacity" type="range" min="5" max="100" step="5" value={values.opacity_pct} oninput={(event) => set({ opacity_pct: Number(event.currentTarget.value) })} />
      </ToolField>
      {#if laid === null}{@render lock()}{/if}
    </div>
    <div class="group">
      <ToolField name={t('blueprint.name')} control="blueprint-name" hint={taken ? t('blueprint.taken') : ''} now>
        {#if laid === null}
          <input id="blueprint-name" type="text" spellcheck="false" autocomplete="off" value={values.name} oninput={(event) => set({ name: event.currentTarget.value })} />
        {:else}
          <span>{readable(laid.id)}</span>
        {/if}
      </ToolField>
      <OriginFields id="blueprint" file={image.file} origin={values} onchange={set} />
    </div>
  </div>
  <ToolAnswer {draft} bind:height={foot} />
</ToolPanel>

<style>
  .file {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 10px;
    font-size: 12px;
    color: var(--muted);
  }
  .file strong {
    flex-basis: 100%;
    color: var(--text);
    overflow-wrap: anywhere;
  }
  .file :global(.btn) {
    margin-left: auto;
  }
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
  .fields :global(select.unit) {
    flex: none;
    padding-inline: 4px;
  }
  .lead {
    white-space: nowrap;
    color: var(--muted);
  }
  .now {
    margin: 0;
    font-size: 12px;
  }
  .tick {
    display: flex;
    align-items: baseline;
    gap: 6px;
  }
  .tick input {
    margin: 0;
    transform: translateY(1px);
  }
</style>
