<script lang="ts">
  // The fields of a tool's form, and the buttons that send it. The
  // right-click menu shows them in a dialog (F-120) and the Design tool bar
  // in a panel beside the view (F-902; docs/architecture.md, "Right-click
  // menu" and "Design tool bar"). They come from the tool's input schema.
  // "Add" sends one edit_call, the call the AI makes for the same feature
  // (F-902, AC-23). A refusal shows here and the form stays open.
  import { getContext, onMount, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { componentTitle, holesText, rangeOf, rangeText, unmeasuredText } from '../lib/component-text';
  import type { EditResult, InputValue } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';
  import { interfaceWord } from '../lib/interfaces';
  import { featureName, partName, placeName, readable } from '../lib/names.svelte';
  import { fieldName, optionName, pickHint, toolName } from '../lib/menu/actions';
  import type { DesignTool } from '../lib/menu/design-bar';
  import type { EditMenu, Question } from '../lib/menu/edit-menu.svelte';
  import {
    choicesOf,
    componentPoints,
    cutsAway,
    inputOf,
    movedFrom,
    pairsOf,
    PICKED,
    screwAt,
    shownFields,
    startValues,
    stillOffered,
    takesPick,
    type ComponentPoints,
    type ShownField,
    type ToolForm,
    type Values,
  } from '../lib/menu/forms';
  import type { FieldKind } from '../lib/menu/schema';
  import { selectionLabel } from '../lib/selection-label';
  import type { View } from '../lib/view.svelte';
  import { warningNotes } from '../lib/warnings';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import Icon from './Icon.svelte';
  import Notice from './Notice.svelte';
  import Working from './Working.svelte';

  let {
    form,
    typed = $bindable({}),
    scope,
    locked = null,
    keepsFocus = () => false,
    onclose,
    onquestion,
  }: {
    form: ToolForm;
    /** What the user typed or picked, by field. Every other field holds what the form starts with. */
    typed?: Values;
    /** What the ids of the form's actions start with. The bar's forms each have their own, since one opens as another closes. */
    scope: 'tool' | `design.${DesignTool}`;
    /** Why the core takes no change now, if so. */
    locked?: MessageKey | null;
    /** Whether the user is still choosing in a field outside this form as it opens, so it leaves the focus there. */
    keepsFocus?: () => boolean;
    /** The form is done, or the user leaves it. */
    onclose: () => void;
    /** A tool that needs the user's OK asks for it instead of running (F-209). */
    onquestion?: (question: Question) => void;
  } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');
  const view = getContext<View>('view');

  /** A call as it was sent, to tell whether what came back is still about the form. */
  interface Sent {
    key: string;
    /** The tool's refusal, or `null` when the call did not reach it; `core.failure` then says why. */
    result: EditResult | null;
    /** The feature the call would have added, when its part had none of that name. */
    adds: { part: string; id: string } | null;
  }

  /** Whether the project tree stays usable beside the form, so a click there fills it. */
  const beside = $derived(form.field === null);
  const name = $derived(toolName(form.tool.name));
  const part = $derived(core.parts.find((p) => p.id === form.target.part));
  /** The points of the components a hole can be made for: in the part, or by themselves in the project. */
  const points = $derived(componentPoints(part, core.components.components, core));
  /** The library's components that can be read (F-400). */
  const library = $derived(core.components.components.flatMap(({ id, spec, unmeasured }) => (spec ? [{ id, spec, unmeasured }] : [])));
  const filled = $derived.by((): Values => {
    const all = { ...startValues(form, part, name), ...stillOffered(form, part, typed, points) };
    // The mounting holes of a component say which screw goes there. What the user typed stays.
    return form.tool.name === 'add_hole' && typed.size === undefined ? { ...all, size: screwAt(all, points, core.components.components) } : all;
  });
  /** How long the picked component can stand, when its place decides (F-404). */
  const range = $derived(rangeOf(library.find((c) => c.id === filled.component)?.spec));
  const fixedLength = $derived(form.tool.name === 'add_component' && range === null);
  const values = $derived<Values>(fixedLength ? { ...filled, length_mm: '' } : filled);
  const fields = $derived(shownFields(form, values).filter((field) => !(fixedLength && field.name === 'length_mm')));
  const moved = $derived(movedFrom(form, values, part));
  const input = $derived(inputOf(form, values, core.parameters.map((p) => p.name)));
  const own = $derived((form.tool.input.properties ?? {}) as Record<string, unknown>);
  /** The form is gone, such as after a change of mode: a late answer closes nothing else. */
  let gone = false;
  let last = $state.raw<Sent | null>(null);
  /** The refusal of the last try. It is about that call, so another input hides it. */
  const refused = $derived(last && last.key === JSON.stringify(input) ? last : null);
  let frame = $state<HTMLElement>();

  function unit(field: string): string {
    if (field.endsWith('_mm')) return 'mm';
    return field.endsWith('_deg') ? '°' : '';
  }

  function text(field: string): string {
    const value = values[field];
    return typeof value === 'string' ? value : '';
  }

  /** What the field of a size is called for the kind of hole or standard part that is picked: with a size of that kind. */
  function sizeName(kind: Values[string] | undefined): MessageKey {
    if (kind === 'bearing' || kind === 'bearing_seat') return 'field.size.bearing';
    return kind === 'shaft' ? 'field.size.shaft' : 'field.size';
  }

  /** The name of a field that means something else in this form, if it does. */
  function ownName(field: string, kind: FieldKind): string | undefined {
    if (kind.kind === 'base' && field === 'on') return t('field.on.base');
    if (field === 'size') return t(sizeName(values.kind));
    // A bearing's seat takes no layer that has to be drilled out (F-505).
    return field === 'bridge' && values.kind === 'bearing_seat' ? t('field.bridge.seat') : undefined;
  }

  /** The picked word of a choice, or none when the field does not offer it now. */
  function picked(field: string, options: string[]): string {
    return options.includes(text(field)) ? text(field) : '';
  }

  function list(field: string): string[] {
    const value = values[field];
    return Array.isArray(value) ? value : [];
  }

  /** What the line under a field says, if it has one, such as the words a number field also takes. */
  function hintFor(field: string, kind: FieldKind): string | null {
    if (kind.kind === 'quantity' && kind.words.length > 0) return t('form.words', { words: kind.words.join(', ') });
    if (kind.kind === 'sketch' && choicesOf('sketch', form, part).length === 0) return t('form.noSketch');
    if (kind.kind === 'sketch' && beside && text(field) === '') return t('form.pickSketch');
    if (kind.kind === 'component') return componentHint(text(field));
    if (field === 'length_mm' && form.tool.name === 'add_component' && range) return rangeText(range);
    if (kind.kind === 'base' && text(field) === '') return t(kind.takes === 'edge' ? 'form.orEdge' : 'form.orFace');
    if (field === 'height_mm') return t('form.capital');
    if (field === 'diametral_pitch') return t('form.perInch');
    if (field === 'module_mm') return t('form.module');
    if (field === 'bore.diameter_mm') return t(values.bought === true ? 'form.shaftBought' : 'form.shaft');
    if (field === 'bore.across_flat_mm') return t('form.acrossFlat');
    if (field === 'bought') return t('form.boughtGear');
    if (field === 'pressure_angle_deg') return t('form.pressureAngle');
    if (field.endsWith('angle_deg')) return t(form.tool.name === 'add_text' ? 'form.upright' : 'form.fullTurn');
    if (field === 'direction' && form.tool.name === 'add_extrude' && cutsAway(values, part)) return t('form.cutsAway');
    return field === 'alias' && moved !== null ? t('form.aliasMoves', { alias: text(field).trim(), face: moved }) : null;
  }

  /** What to know about the library's component `id`: which of its sizes nobody has measured (F-402). */
  function componentHint(id: string): string | null {
    const open = library.find((c) => c.id === id)?.unmeasured ?? [];
    return open.length > 0 ? unmeasuredText(open) : null;
  }

  const POINTS: Record<ComponentPoints['item'], MessageKey> = {
    'mount.holes': 'form.atHoles',
    m1: 'form.atFirst',
    m2: 'form.atSecond',
    shaft: 'form.atShaft',
  };

  /** What the line under a field of positions says while it holds a component's points: which screws go there. */
  function pointsHint(word: string): string {
    const at = points.find((p) => p.word === word);
    const spec = at?.item !== 'shaft' ? library.find((c) => c.id === at?.component)?.spec : undefined;
    if (spec?.eyes) return t('component.holesPlain', { thread: spec.eyes.thread });
    return spec?.mount ? holesText(spec.mount.holes) : t('form.atComponentHint');
  }

  /** Whether faces or edges of the part are selected that the form cannot take. */
  const misfit = $derived(
    form.target.references.length > 0 || core.selectedRefs.some((s) => s.part === form.target.part && s.reference !== null),
  );

  function set(field: string, value: string | boolean | string[]): void {
    typed = { ...typed, [field]: value };
  }

  /** One more position, such as the next screw's: a hole for each is one feature. */
  function addPosition(field: string): void {
    set(field, [...list(field), '', '']);
    void tick().then(() => [...(frame?.querySelectorAll<HTMLInputElement>('.positions input') ?? [])].at(-2)?.focus());
  }

  function dropPosition(field: string, n: number): void {
    set(field, list(field).filter((_, i) => Math.floor(i / 2) !== n));
    void tick().then(() => frame?.querySelector<HTMLInputElement>('.positions input')?.focus());
  }

  /** The arrows a text can hold, which few keyboards have. */
  const ARROWS = [
    { sign: '←', name: 'form.arrowLeft' },
    { sign: '↑', name: 'form.arrowUp' },
    { sign: '→', name: 'form.arrowRight' },
    { sign: '↓', name: 'form.arrowDown' },
  ] as const satisfies { sign: string; name: MessageKey }[];

  /** Puts `sign` into a text field where the cursor stands, or in place of what is selected there. */
  function insert(field: string, sign: string): void {
    const box = frame?.querySelector<HTMLInputElement>(`#tool-${field}`);
    if (!box) return;
    const from = box.selectionStart ?? box.value.length;
    const to = box.selectionEnd ?? from;
    set(field, box.value.slice(0, from) + sign + box.value.slice(to));
    void tick().then(() => {
      box.focus();
      box.setSelectionRange(from + sign.length, from + sign.length);
    });
  }

  /** The user's way out. A call under way can no longer be taken back, so the form waits for its answer. */
  export function cancel(): void {
    if (!menu.sending) onclose();
  }

  /** Puts the focus into the first value to type, or into the first field when each has one. */
  export function focus(): void {
    const texts = [...(frame?.querySelectorAll<HTMLInputElement | HTMLSelectElement>('.field input, .field select') ?? [])];
    (texts.find((field) => field.value === '') ?? texts[0])?.focus();
  }

  async function apply(): Promise<void> {
    const call: Record<string, InputValue> | null = input;
    if (!call || menu.sending || locked !== null) return;
    const id = typeof call.id === 'string' ? call.id : null;
    const at = form.target.part;
    const label = t(id === null ? 'edit.tool' : 'edit.add', { feature: id === null ? partName(at) : `${partName(at)} · ${readable(id)}`, tool: name });
    if (form.tool.risk === 'confirm') {
      onquestion?.({ tool: form.tool.name, input: call, label, title: name, text: t('confirm.tool'), yes: 'confirm.run' });
      return;
    }
    const isNew = part?.features.every((f) => f.id !== id) ?? false;
    menu.sending = true;
    const result = await core.edit(form.tool.name, call, label);
    menu.sending = false;
    if (gone) return;
    if (result?.ok) {
      // The new feature is picked, so its properties show what changed.
      if (id !== null) {
        core.select(at, id);
        // They hold a warning too, such as a cut that takes nothing away, which nothing in the view shows.
        if (warningNotes(result.warnings, core).some(({ tone }) => tone === 'warn')) view.show({ part: at, feature: id });
      }
      onclose();
    } else {
      last = { key: JSON.stringify(call), result, adds: isNew && id !== null ? { part: at, id } : null };
    }
  }

  // The user took a fix the core offered for the refused call (F-214): the
  // feature is there now, so the form is done.
  $effect(() => {
    const adds = last?.adds;
    if (adds && adds.part === part?.id && part.features.some((f) => f.id === adds.id)) onclose();
  });

  $effect.pre(() => {
    const removes = [
      actions.register({
        id: `${scope}.apply`,
        label: () => ('id' in own ? 'form.add' : 'form.apply'),
        palette: false,
        enabled: () => input !== null && !menu.sending && locked === null,
        why: () => locked,
        run: () => void apply(),
      }),
      actions.register({ id: `${scope}.cancel`, label: () => 'form.cancel', palette: false, enabled: () => !menu.sending, run: cancel }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  onMount(() => {
    if (!keepsFocus()) focus();
    return () => (gone = true);
  });

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing && event.target instanceof HTMLInputElement) {
      event.preventDefault();
      actions.run(`${scope}.apply`);
    }
  }
</script>

{#snippet label(field: string, optional: boolean, name = fieldName(field))}
  <label for={`tool-${field}`}>{name}{#if optional}<span class="optional">{t('form.optional')}</span>{/if}</label>
{/snippet}

<!-- What is picked in the view for a field, or what to pick. -->
{#snippet picks(field: string, kind: Extract<FieldKind, { kind: 'pick' | 'base' }>)}
  <div class="picks" role="status">
    {#if takesPick(form, field)}
      <ul aria-label={fieldName(field)}>
        {#each form.target.references as reference, i (i)}
          <li>{selectionLabel({ part: form.target.part, kind: 'face' in reference ? 'face' : 'edge', reference })}</li>
        {/each}
      </ul>
    {:else}
      {#if misfit}<p class="hint other">{t(kind.takes === 'edge' ? 'form.notEdge' : 'form.notFace')}</p>{/if}
      <p class="hint now">{pickHint(kind)}</p>
    {/if}
  </div>
{/snippet}

{#snippet ask({ name: field, kind, required }: ShownField)}
  {#if kind.kind === 'features' || kind.kind === 'sketches'}
    {@const options = choicesOf(kind.kind, form, part)}
    {@const ticked = list(field)}
    <fieldset class="field features">
      <legend>{fieldName(field)}</legend>
      <div class="ticks">
        {#each options as id (id)}
          <label class="tick">
            <input
              type="checkbox"
              checked={ticked.includes(id)}
              onchange={(event) => {
                const others = ticked.filter((f) => f !== id);
                const now = event.currentTarget.checked ? [...others, id] : others;
                // A loft runs through its sketches as they were ticked; copies follow the part's order.
                set(field, kind.kind === 'sketches' ? now : options.filter((f) => now.includes(f)));
              }}
            />
            {featureName(form.target.part, id)}
            {#if kind.kind === 'sketches' && ticked.includes(id)}<span class="place">{ticked.indexOf(id) + 1}</span>{/if}
          </label>
        {:else}
          <p class="hint">{t(kind.kind === 'sketches' ? 'form.noSketch' : 'form.noFeatures')}</p>
        {/each}
      </div>
      {#if kind.kind === 'sketches' && options.length > 0}
        <p class="hint">{t(options.length > 1 ? 'form.sketchesHint' : 'form.oneSketch')}</p>
      {:else if beside && options.length > 0 && ticked.length === 0}
        <p class="hint">{t('form.pickFeatures')}</p>
      {/if}
    </fieldset>
  {:else if kind.kind === 'pick'}
    <div class="field" role="group" aria-label={fieldName(field)}>
      <span class="name">{fieldName(field)}</span>
      {@render picks(field, kind)}
    </div>
  {:else if kind.kind === 'position' || kind.kind === 'point'}
    {@const typed = list(field)}
    {@const pairs = pairsOf(typed)}
    {@const at = text(field)}
    <div class="field positions" role="group" aria-label={fieldName(field)}>
      <span class="name">{fieldName(field)}</span>
      <div class="pairs">
        {#if kind.kind === 'position' && kind.component && points.length > 0}
          <!-- A component knows where its holes are, in the part or over it (F-404). -->
          <select
            aria-label={t('form.whereAt')}
            aria-describedby={`tool-${field}-hint`}
            value={at}
            onchange={(event) => set(field, event.currentTarget.value === '' ? ['', ''] : event.currentTarget.value)}
          >
            <option value="">{t('form.atTyped')}</option>
            {#each points as { word, feature, alone, item } (word)}
              {@const what = alone === null ? featureName(form.target.part, feature) : placeName(feature, alone)}
              <option value={word}>{t(POINTS[item], { feature: what })}</option>
            {/each}
          </select>
        {/if}
        {#each pairs as pair, n (n)}
          <div class="value">
            {#each ['X', 'Y'] as axis, i (axis)}
              <input
                type="text"
                inputmode="decimal"
                spellcheck="false"
                autocomplete="off"
                placeholder={axis}
                aria-label={pairs.length > 1
                  ? t('form.axisOf', { field: fieldName(field), number: n + 1, axis })
                  : t('form.axis', { field: fieldName(field), axis })}
                aria-describedby={`tool-${field}-hint`}
                value={pair[i]}
                oninput={(event) => set(field, typed.map((was, j) => (j === 2 * n + i ? event.currentTarget.value : was)))}
              />
            {/each}
            <span class="unit">mm</span>
            {#if pairs.length > 1}
              <button type="button" class="ib less" aria-label={t('form.lessPosition', { number: n + 1 })} title={t('form.lessPosition', { number: n + 1 })} onclick={() => dropPosition(field, n)}>
                <Icon name="close" size={12} />
              </button>
            {/if}
          </div>
        {/each}
        {#if kind.kind === 'position' && at === ''}
          <button type="button" class="tb more" onclick={() => addPosition(field)}><Icon name="plus" size={12} />{t('form.morePosition')}</button>
        {/if}
      </div>
      <p class="hint" id={`tool-${field}-hint`}>{at === '' ? t('form.positionHint') : pointsHint(at)}</p>
    </div>
  {:else}
    {@const hint = hintFor(field, kind)}
    <div class="field">
      {@render label(field, !required, ownName(field, kind))}
      <div class="value">
        {#if kind.kind === 'component'}
          <select
            id={`tool-${field}`}
            aria-describedby={hint ? `tool-${field}-hint` : undefined}
            value={text(field)}
            onchange={(event) => set(field, event.currentTarget.value)}
          >
            {#if text(field) === ''}<option value="">{t('form.choose')}</option>{/if}
            {#each library as { id, spec } (id)}<option value={id}>{componentTitle(spec)}</option>{/each}
          </select>
        {:else if kind.kind === 'interface'}
          <select id={`tool-${field}`} value={text(field)} onchange={(event) => set(field, event.currentTarget.value)}>
            {#if text(field) === ''}<option value="">{t('form.choose')}</option>{/if}
            {#each core.interfaces as shared (shared.name)}<option value={shared.name}>{shared.name}, {interfaceWord(shared)}</option>{/each}
          </select>
        {:else if kind.kind === 'choice' || kind.kind === 'sketch' || kind.kind === 'base'}
          {@const options =
            kind.kind === 'choice' ? kind.options : kind.kind === 'base' ? [...kind.words, PICKED] : choicesOf('sketch', form, part)}
          <select
            id={`tool-${field}`}
            aria-describedby={hint ? `tool-${field}-hint` : undefined}
            value={picked(field, options)}
            onchange={(event) => set(field, event.currentTarget.value)}
          >
            {#if picked(field, options) === '' || !required}<option value="">{t(required ? 'form.choose' : 'form.default')}</option>{/if}
            {#each options as option (option)}
              <option value={option}>
                {#if kind.kind === 'sketch'}{featureName(form.target.part, option)}{:else if kind.kind === 'base' && option === PICKED}{t(kind.takes === 'edge' ? 'form.anEdge' : 'form.aFace')}{:else}{optionName(option, field)}{/if}
              </option>
            {/each}
          </select>
        {:else if kind.kind === 'switch'}
          <input
            id={`tool-${field}`}
            type="checkbox"
            checked={values[field] === true}
            onchange={(event) => set(field, event.currentTarget.checked)}
          />
        {:else}
          <input
            id={`tool-${field}`}
            type="text"
            inputmode={kind.kind === 'quantity' && kind.words.length === 0 ? 'decimal' : 'text'}
            spellcheck="false"
            autocomplete="off"
            title={kind.kind === 'quantity' ? t('form.quantityTitle') : undefined}
            aria-describedby={hint ? `tool-${field}-hint` : undefined}
            value={text(field)}
            oninput={(event) => set(field, event.currentTarget.value)}
          />
          {#if unit(field)}<span class="unit">{unit(field)}</span>{/if}
        {/if}
      </div>
      {#if kind.kind === 'text' && field === 'text'}
        <div class="arrows" role="group" aria-label={t('form.arrows')}>
          {#each ARROWS as { sign, name: arrow } (sign)}
            <button type="button" class="ib" aria-label={t(arrow)} title={t(arrow)} onclick={() => insert(field, sign)}>{sign}</button>
          {/each}
        </div>
      {/if}
      {#if hint}<p class="hint" id={`tool-${field}-hint`}>{hint}</p>{/if}
      {#if kind.kind === 'component'}
        <button type="button" class="tb more" onclick={() => view.openLibrary(text(field) || undefined)}>{t('form.library')}</button>
      {/if}
      {#if kind.kind === 'base' && text(field) === PICKED}{@render picks(field, kind)}{/if}
    </div>
  {/if}
{/snippet}

<!-- Enter in a field sends the form, as its button does. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="fields" bind:this={frame} {onkeydown}>
  {#each fields as field (field.name)}{@render ask(field)}{/each}
  {#if 'id' in own || 'intent' in own}
    <div class="about">
      {#each ['id', 'intent'].filter((field) => field in own) as field (field)}
        <div class="field">
          {@render label(field, false)}
          <div class="value">
            <input
              id={`tool-${field}`}
              type="text"
              spellcheck={field === 'intent'}
              autocomplete="off"
              value={text(field)}
              oninput={(event) => set(field, event.currentTarget.value)}
            />
          </div>
        </div>
      {/each}
    </div>
  {/if}
  {#if refused?.result}<EditResultLine result={refused.result} />{/if}
  {#if refused && !refused.result && core.failure}<Notice failure={core.failure} dismiss={false} />{/if}
  {#if locked}<p class="hint" role="status">{t(locked)}</p>{/if}
</div>
<div class="choices">
  <Working busy={menu.sending} />
  <ActionButton id={`${scope}.cancel`} variant="text" tone="secondary" />
  <ActionButton id={`${scope}.apply`} variant="text" tone="primary" />
</div>

<style>
  .fields {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .field {
    display: grid;
    grid-template-columns: var(--label, 120px) minmax(0, 1fr);
    align-items: center;
    gap: 2px 10px;
    margin: 0;
    padding: 0;
    border: 0;
    min-width: 0;
  }
  .field > label,
  .name,
  legend {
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
  .pairs {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }
  .positions .name {
    align-self: start;
    padding-top: 5px;
  }
  .less {
    width: 20px;
    height: 20px;
    margin: 0 -4px 0 -2px;
  }
  .more {
    align-self: flex-start;
    display: flex;
    align-items: center;
    gap: 4px;
    margin-left: -6px;
    padding: 2px 6px;
    font-size: 12px;
    color: var(--accent);
  }
  .value input[type='text'],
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
  .arrows {
    grid-column: 2;
    display: flex;
    gap: 2px;
    margin-left: -4px;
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
  }
  .hint.now {
    color: var(--text);
  }
  .hint.other {
    color: var(--warn);
  }
  .picks {
    grid-column: 2;
    min-width: 0;
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .picks ul {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 96px;
    overflow-y: auto;
  }
  legend {
    padding: 0 0 4px;
  }
  .features .hint {
    margin-top: 4px;
  }
  .place {
    margin-left: auto;
    min-width: 16px;
    border-radius: 8px;
    background: var(--accent-soft);
    color: var(--accent);
    font-size: 11px;
    text-align: center;
  }
  .features {
    display: block;
  }
  .ticks {
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-height: 140px;
    overflow-y: auto;
    padding: 6px 8px;
    border: 1px solid var(--card-line);
    border-radius: 6px;
    background: var(--card);
  }
  .tick {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .about {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding-top: 10px;
    border-top: 1px solid var(--divider);
  }
  .choices {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 4px;
  }
  .choices :global(.btn) {
    min-height: 32px;
    padding: 5px 14px;
  }
</style>
