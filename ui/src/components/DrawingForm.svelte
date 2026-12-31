<script lang="ts">
  // The form for an SVG or DXF file the user picked (F-701, F-709;
  // docs/architecture.md, "Outlines from drawings"): a picture of the
  // outlines found in it and what of the file cannot be used, how wide they
  // are, where they go, and what follows: an engraving, a plate or a sketch
  // alone. The view shows the result as a ghost, and "Add" sends everything
  // as one undo step (AC-23).
  import { getContext, onMount, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { PickedDrawing, PickedFile } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName, readable } from '../lib/names.svelte';
  import { optionName } from '../lib/menu/actions';
  import { Draft } from '../lib/menu/draft.svelte';
  import { drawingCalls, heightOf, isDxf, leftOut, pictureOf, startDrawing, type DrawingTarget, type DrawingValues } from '../lib/menu/drawing';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { targetIn } from '../lib/menu/forms';
  import { BASE_PLANES, newPart, nextSteps } from '../lib/menu/shapes';
  import { numberIn } from '../lib/component-form';
  import { ownParts, sizeText } from '../lib/references';
  import { selectionLabel } from '../lib/selection-label';
  import ActionButton from './ActionButton.svelte';
  import OriginFields from './OriginFields.svelte';
  import ToolAnswer from './ToolAnswer.svelte';
  import ToolField from './ToolField.svelte';
  import ToolPanel from './ToolPanel.svelte';

  let { picked }: { picked: PickedFile & { drawing: PickedDrawing } } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');

  /** The parts an outline can go into: not one that only holds a file. */
  const parts = $derived(ownParts(core));
  /** Where it goes: a part, by its id, or `''` for a new one, as a DXF file is mostly a plate of its own unless a face is picked for it. */
  let into = $state(
    untrack(() => {
      const plate = isDxf(picked.file) && core.selectedRefs.length === 0;
      return (plate ? undefined : ownParts(core).find((p) => p.id === core.partInView?.id)?.id) ?? '';
    }),
  );
  let typed = $state.raw<Partial<DrawingValues>>({});
  let frame = $state<HTMLElement>();
  let foot = $state(0);

  const drawing = $derived(picked.drawing);
  const part = $derived(parts.find((p) => p.id === into) ?? null);
  const picks = $derived(part ? targetIn(part, core.selectedRefs, core.meshes) : null);
  const target = $derived.by((): DrawingTarget => {
    if (part) return { part: part.id, made: null, body: picks?.body ?? null, face: picks && menu.flatFace(picks) };
    // The file's own name stays off the part: a part's name reaches the assistant (NF-12).
    const made = newPart(t('drawing.newPartName'), core.parts);
    return { part: made.part, made: { tool: 'create_part', input: made }, body: null, face: null };
  });
  const values = $derived(startDrawing(typed, target, picked, drawing, part?.features ?? [], core.imports, t('drawing.reason')));
  const calls = $derived(drawingCalls(values, picked, target, core.imports, core.parameters.map((p) => p.name)));
  // A sketch alone changes nothing the view draws.
  const draft = new Draft(core, menu, () => calls, (preview) => (values.then === 'sketch' ? null : preview));

  const picture = $derived(pictureOf(drawing, values.frame));
  const missing = $derived(leftOut(drawing));
  const usable = $derived(drawing.loops.length > 0);
  const widthHint = $derived.by(() => {
    const height = heightOf(values, drawing);
    const size = height === null ? '' : t('import.sizeNow', { size: sizeText([numberIn(values.width_mm)!, height]) });
    const unknown = drawing.unit_mm !== null ? '' : t(isDxf(picked.file) ? 'drawing.noUnit' : 'drawing.noSize');
    return [size, unknown].filter((text) => text !== '').join('. ');
  });

  // A face picked in the view is where the outlines go, and its part the one they go into.
  let seen = untrack(() => JSON.stringify(core.selectedRefs));
  $effect.pre(() => {
    const now = JSON.stringify(core.selectedRefs);
    untrack(() => {
      if (now === seen) return;
      seen = now;
      const of = [...new Set(core.selectedRefs.map((s) => s.part))];
      if (of.length !== 1 || !parts.some((p) => p.id === of[0])) return;
      goTo(of[0]!);
      if (target.face !== null) forget('on');
    });
  });

  function set(change: Partial<DrawingValues>): void {
    typed = { ...typed, ...change };
  }

  /** Lets `field` hold again what the form starts with. */
  function forget(...fields: (keyof DrawingValues)[]): void {
    typed = Object.fromEntries(Object.entries(typed).filter(([name]) => !fields.includes(name as keyof DrawingValues)));
  }

  function goTo(id: string): void {
    if (id === into) return;
    // The plane was the other part's, and so was what follows.
    forget('on', 'then');
    into = id;
  }

  function cancel(): void {
    if (!menu.sending) menu.bar = null;
  }

  async function apply(): Promise<void> {
    const [at, id] = [target.part, values.id.trim()];
    if (!(await draft.send(t('edit.add', { feature: `${into === '' ? t('drawing.newPartName') : partName(at)} · ${readable(id)}` })))) return;
    core.select(at, id);
    menu.bar = null;
  }

  $effect.pre(() => {
    const removes = [
      actions.register({ id: 'design.import.apply', label: () => 'form.add', palette: false, enabled: () => draft.ready, run: () => void apply() }),
      actions.register({ id: 'design.import.cancel', label: () => 'form.cancel', palette: false, enabled: () => !menu.sending, run: cancel }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  // How thick a new plate is, the user has to say. Else it is the width, ready to be typed over.
  onMount(() => {
    const [width, height] = ['#drawing-width', '#drawing-distance'].map((id) => frame?.querySelector<HTMLInputElement>(id));
    (into === '' && height?.value === '' ? height : width)?.select();
  });

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing && event.target instanceof HTMLInputElement) {
      event.preventDefault();
      actions.run('design.import.apply');
    }
  }
</script>

{#snippet text(id: string, value: string, change: (text: string) => void, label: string | undefined = undefined, disabled = false)}
  <input
    {id}
    type="text"
    inputmode="decimal"
    spellcheck="false"
    autocomplete="off"
    title={t('form.quantityTitle')}
    aria-label={label}
    {disabled}
    {value}
    oninput={(event) => change(event.currentTarget.value)}
  />
{/snippet}

<ToolPanel title={t('drawing.title')} oncancel={cancel}>
  <div class="file">
    <strong>{picked.name}</strong>
    <span>{t('drawing.holds', { count: drawing.loops.length })}</span>
    <ActionButton id="import.pick" variant="text" tone="secondary" />
  </div>
  {#if usable || picture.left}
    <svg class="picture" viewBox={picture.viewBox} role="img" aria-label={t('drawing.picture')}>
      <!-- The plane's second axis points up, and an SVG's down. -->
      <g transform="scale(1 -1)">
        <path class="used" d={picture.used} />
        <path class="out" d={picture.out} />
        <path class="left" d={picture.left} />
      </g>
    </svg>
  {/if}
  {#if missing.length > 0}
    <details class="missing" open={!usable}>
      <summary>{t('drawing.leftOut', { what: missing.map(({ name, count }) => t(name, { count })).join(', ') })}</summary>
      <ul>
        {#each missing as { kind, name, help, count } (kind)}
          <li data-left={kind}><strong>{t(name, { count })}</strong> {t(help)}</li>
        {/each}
      </ul>
    </details>
  {/if}
  {#if usable}
    <!-- Enter in a field sends the form, as its button does. -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="fields" bind:this={frame} style:--foot="{foot}px" {onkeydown}>
      <ToolField name={t('drawing.width')} control="drawing-width" unit="mm" hint={widthHint} now>
        {@render text('drawing-width', values.width_mm, (width) => set({ width_mm: width }))}
      </ToolField>
      {#if drawing.inside !== null}
        <label class="tick">
          <input type="checkbox" checked={!values.frame} onchange={(event) => set({ frame: !event.currentTarget.checked })} />
          <span>{t('drawing.frame')}</span>
        </label>
      {/if}
      <div class="then">
        <div class="ways" role="radiogroup" aria-label={t('drawing.then')}>
          {#each nextSteps(target.body) as then (then)}
            <label class:on={values.then === then}>
              <input type="radio" name="drawing-then" checked={values.then === then} onchange={() => set({ then })} />
              {t(`shape.then.${then}`)}
            </label>
          {/each}
        </div>
        {#if values.then === 'sketch'}
          <p class="hint">{t('shape.sketchHint')}</p>
        {:else if values.then === 'cut'}
          <ToolField name={t('shape.depth')} control="drawing-distance" unit="mm" hint={values.through ? '' : t('drawing.depthHint')}>
            {@render text('drawing-distance', values.through ? '' : values.distance_mm, (depth) => set({ distance_mm: depth }), undefined, values.through)}
          </ToolField>
          <label class="tick">
            <input type="checkbox" checked={values.through} onchange={(event) => set({ through: event.currentTarget.checked })} />
            <span>{t('shape.through')}</span>
          </label>
        {:else}
          <ToolField name={t('shape.height')} control="drawing-distance" unit="mm">{@render text('drawing-distance', values.distance_mm, (height) => set({ distance_mm: height }))}</ToolField>
        {/if}
      </div>
      <ToolField name={t('design.part')} control="drawing-part">
        <select id="drawing-part" value={into} onchange={(event) => goTo(event.currentTarget.value)}>
          {#each parts as { id } (id)}<option value={id}>{partName(id)}</option>{/each}
          <option value="">{t('import.newPart')}</option>
        </select>
      </ToolField>
      <ToolField
        name={t('shape.on')}
        control="drawing-on"
        now
        hint={values.on !== 'face' ? '' : target.face ? selectionLabel({ part: target.part, kind: 'face', reference: target.face }) : t(picks?.references.length ? 'shape.notFlat' : 'form.pickFace')}
      >
        <select id="drawing-on" value={values.on} onchange={(event) => set({ on: event.currentTarget.value as DrawingValues['on'] })}>
          {#if target.body !== null}<option value="face">{t('form.aFace')}</option>{/if}
          {#each BASE_PLANES as plane (plane)}<option value={plane}>{optionName(plane)}</option>{/each}
        </select>
      </ToolField>
      {#if values.on !== 'face'}
        <ToolField name={t('field.plane.offset_mm')} control="drawing-offset" optional unit="mm">{@render text('drawing-offset', values.offset_mm, (offset) => set({ offset_mm: offset }))}</ToolField>
      {/if}
      <ToolField name={t('drawing.middle')} unit="mm" hint={t(values.on === 'face' ? 'form.positionHint' : 'shape.centreHint')}>
        {#each ['X', 'Y'] as axis, i (axis)}
          {@render text(`drawing-at-${axis}`, values.centre_mm[i]!, (at) => set({ centre_mm: i === 0 ? [at, values.centre_mm[1]] : [values.centre_mm[0], at] }), t('form.axis', { field: t('drawing.middle'), axis }))}
        {/each}
      </ToolField>
      <ToolField name={t('shape.angle')} control="drawing-angle" optional unit="°">{@render text('drawing-angle', values.angle_deg, (angle) => set({ angle_deg: angle }))}</ToolField>
      <div class="group">
        {#each [['id', values.id], ['intent', values.intent]] as const as [field, value] (field)}
          <ToolField name={t(`field.${field}`)} control={`drawing-${field}`}>
            <input id={`drawing-${field}`} type="text" spellcheck={field === 'intent'} autocomplete="off" {value} oninput={(event) => set({ [field]: event.currentTarget.value })} />
          </ToolField>
        {/each}
      </div>
      <div class="group"><OriginFields id="drawing" file={picked.file} origin={values} onchange={set} /></div>
    </div>
  {:else}
    <p class="none" role="status">{t('drawing.none')}</p>
  {/if}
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
  .picture {
    box-sizing: border-box;
    flex: none;
    width: 100%;
    height: 132px;
    border: 1px solid var(--divider);
    border-radius: 6px;
    background: var(--card);
  }
  .picture path {
    vector-effect: non-scaling-stroke;
    stroke-width: 1;
  }
  .used {
    fill: color-mix(in srgb, var(--accent) 35%, transparent);
    fill-rule: evenodd;
    stroke: var(--accent);
  }
  .out,
  .left {
    fill: none;
    stroke: var(--muted);
    stroke-dasharray: 3 3;
  }
  .left {
    stroke: var(--warn);
  }
  .missing {
    font-size: 12px;
    color: var(--muted);
  }
  .missing summary {
    color: var(--text);
    cursor: pointer;
  }
  .missing ul {
    margin: 4px 0 0;
    padding-left: 16px;
  }
  .missing strong {
    display: inline-block;
    color: var(--text);
    font-weight: 600;
  }
  .missing strong::first-letter {
    text-transform: uppercase;
  }
  .fields,
  .then,
  .group {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .group {
    padding-top: 8px;
    border-top: 1px solid var(--divider);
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
  .hint,
  .none {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
  .none {
    color: var(--text);
  }
</style>
