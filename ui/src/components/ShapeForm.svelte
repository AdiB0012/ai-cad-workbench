<script lang="ts">
  // The form of the Design tool bar's Sketch (F-107, F-902;
  // docs/architecture.md, "Design tool bar"): a flat shape by its size and
  // place, on a base plane or on a flat face, and what follows it: an
  // extrusion, a cut, or nothing yet. The core answers what each value would
  // make, and the view shows that as a ghost; nothing is committed. "Add"
  // sends the calls the AI makes for the same shape, as one undo step
  // (AC-23). A refusal shows here and the form stays open.
  import { getContext, onMount, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';
  import { partName, readable } from '../lib/names.svelte';
  import { AXES_IN } from '../lib/edit/fields';
  import { optionName } from '../lib/menu/actions';
  import { lockedBy } from '../lib/menu/design-bar';
  import { Draft } from '../lib/menu/draft.svelte';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { targetIn } from '../lib/menu/forms';
  import {
    BASE_PLANES,
    nextSteps,
    pointsOf,
    RUNS,
    shapeCalls,
    SHAPES,
    sizesOf,
    startShape,
    turns,
    type PointField,
    type ShapeTarget,
    type ShapeValues,
  } from '../lib/menu/shapes';
  import { selectionLabel } from '../lib/selection-label';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import Icon from './Icon.svelte';
  import Notice from './Notice.svelte';
  import ToolPanel from './ToolPanel.svelte';
  import Working from './Working.svelte';

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');

  /** The part the form works on: the one picked last, or the only one. */
  let picked = $state<string | null>(untrack(() => core.partInView?.id ?? null));
  const part = $derived(core.parts.find((p) => p.id === picked) ?? (core.parts.length === 1 ? core.parts[0]! : null));
  /** What the user typed or chose. Every other field holds what the form starts with. */
  let typed = $state.raw<Partial<ShapeValues>>({});
  let frame = $state<HTMLElement>();
  /** How high the answer and the buttons are, which stay below the fields. */
  let foot = $state(0);

  /** The faces picked in the view, and the one of them a shape can lie on. */
  const picks = $derived(part ? targetIn(part, core.selectedRefs, core.meshes) : null);
  const face = $derived(picks && menu.flatFace(picks));
  const target = $derived<ShapeTarget | null>(part && picks ? { part: part.id, body: picks.body, face } : null);
  const values = $derived(target && part ? startShape(typed, target, part.features, (shape) => t(`shape.${shape}`)) : null);
  const calls = $derived(target && values ? shapeCalls(values, target, core.parameters.map((p) => p.name)) : null);
  const locked = $derived(lockedBy(core));

  // A sketch alone changes nothing the view draws.
  const draft = new Draft(core, menu, () => calls, (preview) => (values?.then === 'sketch' ? null : preview));
  const shown = $derived(draft.shown);

  // A flat face picked in the view is where the shape goes, and its part the
  // one to work on. "Add a shape…" for what is selected already says so again.
  const selection = $derived(JSON.stringify([menu.opened, core.selectedRefs]));
  let seen = untrack(() => selection);
  $effect.pre(() => {
    const now = selection;
    untrack(() => {
      if (now === seen) return;
      seen = now;
      const parts = [...new Set(core.selectedRefs.map((s) => s.part))];
      if (parts.length !== 1) return;
      goTo(parts[0]!);
      if (face === null) return;
      const { on: _on, ...others } = typed;
      typed = others;
      void tick().then(() => {
        if (document.activeElement === document.body || document.activeElement === null) focus();
      });
    });
  });

  /** Works on the part `id` from now on, where its first shape or the next one goes. */
  function goTo(id: string): void {
    if (id === part?.id) return;
    const { on: _on, ...others } = typed;
    typed = others;
    picked = id;
  }

  function set(change: Partial<ShapeValues>): void {
    typed = { ...typed, ...change };
  }

  /** Puts the focus into the first size to type, or into the first field when each has one. */
  function focus(): void {
    const texts = [...(frame?.querySelectorAll<HTMLInputElement>('input[type="text"]') ?? [])];
    (texts.find((field) => field.value === '' && field.dataset.optional === undefined) ?? texts[0])?.focus();
  }

  // A longer answer takes room from the fields: the one in use stays in sight.
  $effect(() => {
    void foot;
    const field = document.activeElement;
    if (field && frame?.contains(field)) field.scrollIntoView({ block: 'nearest' });
  });

  function close(): void {
    menu.bar = null;
  }

  /** The user's way out. A call under way can no longer be taken back, so the form waits for its answer. */
  function cancel(): void {
    if (!menu.sending) close();
  }

  async function apply(): Promise<void> {
    if (!part || !values) return;
    const [at, id] = [part.id, values.id.trim()];
    if (!(await draft.send(t('edit.add', { feature: `${partName(at)} · ${readable(id)}` })))) return;
    // The new feature is picked, so its properties show what changed.
    core.select(at, id);
    close();
  }

  $effect.pre(() => {
    const removes = [
      actions.register({
        id: 'design.sketch.apply',
        label: () => 'form.add',
        palette: false,
        enabled: () => draft.ready,
        why: () => locked,
        run: () => void apply(),
      }),
      actions.register({ id: 'design.sketch.cancel', label: () => 'form.cancel', palette: false, enabled: () => !menu.sending, run: cancel }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  onMount(focus);

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing && event.target instanceof HTMLInputElement) {
      event.preventDefault();
      actions.run('design.sketch.apply');
    }
  }
</script>

{#snippet size(id: string, name: MessageKey, value: string, change: (text: string) => void, unit: string, optional = false, hint?: MessageKey)}
  <div class="field">
    <label for={`shape-${id}`}>{t(name)}{#if optional}<span class="optional">{t('form.optional')}</span>{/if}</label>
    <div class="value">
      {@render quantity(`shape-${id}`, value, change, optional, hint)}
      {#if unit}<span class="unit">{unit}</span>{/if}
    </div>
    {#if hint}<p class="hint" id={`shape-${id}-hint`}>{t(hint)}</p>{/if}
  </div>
{/snippet}

{#snippet quantity(id: string, value: string, change: (text: string) => void, optional = false, hint?: MessageKey)}
  <input
    {id}
    type="text"
    inputmode="decimal"
    spellcheck="false"
    autocomplete="off"
    title={t('form.quantityTitle')}
    data-optional={optional ? '' : undefined}
    aria-describedby={hint ? `${id}-hint` : undefined}
    {value}
    oninput={(event) => change(event.currentTarget.value)}
  />
{/snippet}

{#snippet point(field: PointField, value: [string, string], hint: MessageKey)}
  <div class="field" role="group" aria-label={t(`shape.${field}`)}>
    <span class="name">{t(`shape.${field}`)}</span>
    <div class="value">
      {#each ['X', 'Y'] as axis, i (axis)}
        <input
          type="text"
          inputmode="decimal"
          spellcheck="false"
          autocomplete="off"
          placeholder={axis}
          title={t('form.quantityTitle')}
          aria-label={t('form.axis', { field: t(`shape.${field}`), axis })}
          aria-describedby={`shape-${field}-hint`}
          value={value[i]}
          oninput={(event) => {
            const [x, y] = value;
            set({ [field]: i === 0 ? [event.currentTarget.value, y] : [x, event.currentTarget.value] });
          }}
        />
      {/each}
      <span class="unit">mm</span>
    </div>
    <p class="hint" id={`shape-${field}-hint`}>{t(hint)}</p>
  </div>
{/snippet}

<ToolPanel title={t('shape.title')} part={part?.id ?? null} onpart={goTo} oncancel={cancel}>
  {#if values && target}
    <!-- Enter in a field sends the form, as its button does. -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="fields" bind:this={frame} style:--foot="{foot}px" {onkeydown}>
      <div class="field">
        <label for="shape-on">{t('shape.on')}</label>
        <div class="value">
          <select id="shape-on" value={values.on} onchange={(event) => set({ on: event.currentTarget.value as ShapeValues['on'] })}>
            {#if target.body !== null}<option value="face">{t('form.aFace')}</option>{/if}
            {#each BASE_PLANES as plane (plane)}<option value={plane}>{optionName(plane)}</option>{/each}
          </select>
        </div>
        {#if values.on === 'face'}
          <p class="hint now" role="status">
            {#if face}{selectionLabel({ part: target.part, kind: 'face', reference: face })}{:else}{t(picks?.references.length ? 'shape.notFlat' : 'form.pickFace')}{/if}
          </p>
        {/if}
      </div>
      {#if values.on !== 'face'}
        {@render size('offset', 'field.plane.offset_mm', values.offset_mm, (text) => set({ offset_mm: text }), 'mm', true)}
        {@render size('tilt', 'shape.tilt', values.tilt_deg, (text) => set({ tilt_deg: text }), '°', true)}
        {#if values.tilt_deg.trim() !== ''}
          <div class="field">
            <label for="shape-about">{t('shape.about')}</label>
            <div class="value">
              <select id="shape-about" value={values.about} onchange={(event) => set({ about: event.currentTarget.value })}>
                {#each AXES_IN[values.on] as axis (axis)}<option value={axis}>{axis}</option>{/each}
              </select>
            </div>
          </div>
          {@render size('hinge', 'shape.hinge', values.hinge_mm, (text) => set({ hinge_mm: text }), 'mm', true, 'shape.hingeHint')}
        {/if}
      {/if}
      <div class="field">
        <span class="name" id="shape-kind">{t('shape.shape')}</span>
        <div class="ways" role="radiogroup" aria-labelledby="shape-kind">
          {#each SHAPES as shape (shape)}
            <label class="icon" class:on={values.shape === shape} title={t(`shape.${shape}`)}>
              <input type="radio" name="shape-kind" aria-label={t(`shape.${shape}`)} checked={values.shape === shape} onchange={() => set({ shape })} />
              <Icon name={shape} size={16} />
            </label>
          {/each}
        </div>
      </div>
      {#if values.shape === 'slot'}
        <div class="field">
          <label for="shape-run">{t('shape.run')}</label>
          <div class="value">
            <select id="shape-run" value={values.run} onchange={(event) => set({ run: event.currentTarget.value as ShapeValues['run'] })}>
              {#each RUNS as run (run)}<option value={run}>{t(`shape.run.${run}`)}</option>{/each}
            </select>
          </div>
        </div>
      {/if}
      {#if values.shape === 'wing'}
        <div class="field">
          <label for="shape-naca">{t('shape.naca')}</label>
          <div class="value">
            <span class="unit">NACA</span>
            <input
              id="shape-naca"
              type="text"
              inputmode="numeric"
              spellcheck="false"
              autocomplete="off"
              maxlength="4"
              aria-describedby="shape-naca-hint"
              value={values.naca}
              oninput={(event) => set({ naca: event.currentTarget.value })}
            />
          </div>
          <p class="hint" id="shape-naca-hint">{t('shape.nacaHint')}</p>
        </div>
      {/if}
      {#each sizesOf(values) as field (field)}
        {@render size(field, `shape.${field}`, values[field], (text) => set({ [field]: text }), field === 'sides' ? '' : 'mm')}
      {/each}
      {#if values.shape === 'polygon'}
        <div class="field">
          <select class="across" aria-label={t('shape.across')} value={values.across} onchange={(event) => set({ across: event.currentTarget.value as ShapeValues['across'] })}>
            <option value="across_flats_mm">{t('shape.across_flats_mm')}</option>
            <option value="across_corners_mm">{t('shape.across_corners_mm')}</option>
          </select>
          <div class="value">
            <input
              type="text"
              inputmode="decimal"
              spellcheck="false"
              autocomplete="off"
              title={t('form.quantityTitle')}
              aria-label={t(`shape.${values.across}`)}
              value={values.polygon_mm}
              oninput={(event) => set({ polygon_mm: event.currentTarget.value })}
            />
            <span class="unit">mm</span>
          </div>
        </div>
      {/if}
      {#each pointsOf(values) as field (field)}
        {@render point(field, values[field], field === 'to_mm' ? 'shape.endsHint' : field === 'leading_edge_mm' ? 'shape.noseHint' : values.on === 'face' ? 'form.positionHint' : 'shape.centreHint')}
      {/each}
      {#if turns(values)}{@render size('angle', 'shape.angle', values.angle_deg, (text) => set({ angle_deg: text }), '°', true)}{/if}
      {#if values.shape === 'wing'}
        <div class="field">
          <label class="tick">
            <input type="checkbox" checked={values.flipped} onchange={(event) => set({ flipped: event.currentTarget.checked })} />
            {t('shape.flipped')}
          </label>
        </div>
        {@render size('tail', 'shape.trailing_edge_mm', values.trailing_edge_mm, (text) => set({ trailing_edge_mm: text }), 'mm', true, 'shape.tailHint')}
      {/if}
      <div class="then">
        <div class="ways" role="radiogroup" aria-label={t('shape.then')}>
          {#each nextSteps(target.body) as then (then)}
            <label class:on={values.then === then}>
              <input type="radio" name="shape-then" checked={values.then === then} onchange={() => set({ then })} />
              {t(`shape.then.${then}`)}
            </label>
          {/each}
        </div>
        {#if values.then === 'sketch'}<p class="hint">{t('shape.sketchHint')}</p>{/if}
      </div>
      {#if values.then === 'cut'}
        <div class="field">
          <label for="shape-distance">{t('shape.depth')}</label>
          <div class="value">
            <input
              id="shape-distance"
              type="text"
              inputmode="decimal"
              spellcheck="false"
              autocomplete="off"
              title={t('form.quantityTitle')}
              disabled={values.through}
              value={values.through ? '' : values.distance_mm}
              oninput={(event) => set({ distance_mm: event.currentTarget.value })}
            />
            <span class="unit">mm</span>
          </div>
          <label class="tick">
            <input type="checkbox" checked={values.through} onchange={(event) => set({ through: event.currentTarget.checked })} />
            {t('shape.through')}
          </label>
        </div>
      {:else if values.then === 'extrude'}
        {@render size('distance', 'shape.height', values.distance_mm, (text) => set({ distance_mm: text }), 'mm')}
      {/if}
      {#if values.on !== 'face' && values.then !== 'sketch'}
        <div class="field">
          <label for="shape-direction">{t('field.direction')}</label>
          <div class="value">
            <select id="shape-direction" value={values.direction} onchange={(event) => set({ direction: event.currentTarget.value as ShapeValues['direction'] })}>
              {#each ['normal', 'reverse', 'symmetric'] as way (way)}<option value={way}>{optionName(way)}</option>{/each}
            </select>
          </div>
        </div>
      {/if}
      <div class="about">
        {#each [['id', values.id], ['intent', values.intent]] as const as [field, text] (field)}
          <div class="field">
            <label for={`shape-${field}`}>{t(`field.${field}`)}</label>
            <div class="value">
              <input
                id={`shape-${field}`}
                type="text"
                spellcheck={field === 'intent'}
                autocomplete="off"
                value={text}
                oninput={(event) => set({ [field]: event.currentTarget.value })}
              />
            </div>
          </div>
        {/each}
      </div>
    </div>
    <!-- What the core answers stays in sight with the buttons, however far the fields scroll. -->
    <div class="choices" bind:offsetHeight={foot}>
      <div class="answer">
        {#if shown?.result}<EditResultLine result={shown.result} />{/if}
        {#if shown && !shown.result && core.failure}<Notice failure={core.failure} dismiss={false} />{/if}
        {#if locked}<p class="hint" role="status">{t(locked)}</p>{/if}
      </div>
      <div class="buttons">
        <Working busy={menu.sending} />
        <ActionButton id="design.sketch.cancel" variant="text" tone="secondary" />
        <ActionButton id="design.sketch.apply" variant="text" tone="primary" />
      </div>
    </div>
  {:else}
    <p class="hint" role="status">{t('design.pickPart')}</p>
  {/if}
</ToolPanel>

<style>
  .fields,
  .about {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .field {
    display: grid;
    grid-template-columns: var(--label) minmax(0, 1fr);
    align-items: center;
    gap: 2px 10px;
    min-width: 0;
  }
  .field > label,
  .name {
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
  input[type='text'],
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
  .fields input,
  .fields select {
    scroll-margin-bottom: var(--foot);
  }
  input:disabled {
    opacity: 0.5;
  }
  /* It stands where the other fields have their name. */
  .across {
    margin-left: -8px;
    padding: 3px 4px;
    font-size: 12px;
    color: var(--muted);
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
  .hint.now {
    color: var(--text);
  }
  .field .ways .icon {
    display: flex;
    justify-content: center;
    min-width: 0;
    padding: 4px 0;
  }
  .then {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding-top: 8px;
    border-top: 1px solid var(--divider);
  }
  .then .ways label {
    flex: 1 1 auto;
    padding: 3px 6px;
    white-space: nowrap;
  }
  .field > .tick {
    grid-column: 2;
    justify-self: start;
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 2px 0;
    color: var(--text);
  }
  .tick input {
    margin: 0;
  }
  .about {
    padding-top: 8px;
    border-top: 1px solid var(--divider);
  }
  .choices {
    display: flex;
    flex-direction: column;
    gap: 6px;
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
