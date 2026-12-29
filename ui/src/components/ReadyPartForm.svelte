<script lang="ts">
  // The short form of a ready-made part (ACW-150; docs/architecture.md,
  // "Ready-made parts"): what the part is called, what it holds, which
  // screws, how thick. The core answers what each field starts with, what
  // it may be and where its value comes from, so a size from the component
  // library, from a wheel or from the steering is there already. The view shows the part as a
  // ghost while the user types or slides; nothing is committed. "Add" makes
  // the whole part with the call the AI makes too, as one undo step
  // (F-105, AC-23). A refusal shows at its field, and the form stays open.
  import { getContext, onMount, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { nameOf } from '../lib/component-list';
  import type { EditResult } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { Coalescer } from '../lib/edit/coalesce';
  import { locale, t } from '../lib/i18n/index.svelte';
  import { lockedBy } from '../lib/menu/design-bar';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { newPart } from '../lib/menu/shapes';
  import { NAME_MAX, nameTaken, partName, readable } from '../lib/names.svelte';
  import {
    fieldKey,
    READY_ID,
    freeName,
    isAngle,
    namesOf,
    numberOf,
    numberText,
    rangeOf,
    readyCall,
    readyForm,
    sliderOf,
    valuesOf,
    withAnswer,
    wordKey,
    type Names,
    type ReadyField,
    type ReadyForm,
    type ReadyPart,
    type Typed,
  } from '../lib/ready';
  import { reasonText } from '../lib/refusal';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import Notice from './Notice.svelte';
  import ToolPanel from './ToolPanel.svelte';
  import Working from './Working.svelte';

  let { ready }: { ready: ReadyPart } = $props();

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');
  const view = getContext<View>('view');

  /** What the user typed or picked. Every other field holds what the core says. */
  let typed = $state.raw<Typed>({});
  let named = $state(untrack(() => freeName(t(`ready.${ready}`), (name) => nameTaken(core.parts, null, name) !== null)));
  /** The form as the core answered it last. A refused value leaves it as it was. */
  let form = $state.raw<ReadyForm | null>(null);
  /** The fields that a component or another part gives, or should. */
  let theirs = new Set<string>();
  let frame = $state<HTMLElement>();
  /** How high the answer and the buttons are, which stay below the fields. */
  let foot = $state(0);

  const fresh = $derived(newPart(named, core.parts, READY_ID));
  /** What the part will be called. */
  const called = $derived(fresh.name ?? readable(fresh.part));
  const taken = $derived(nameTaken(core.parts, null, called) !== null);
  const parameters = $derived(core.parameters.map((p) => p.name));
  const values = $derived(valuesOf(typed, form, parameters));
  const locked = $derived(lockedBy(core));
  const call = $derived(readyCall(ready, fresh, values, locale()));
  // A name changes nothing that shows, so only the answers are asked about.
  const key = $derived(JSON.stringify(values));

  /** The form is gone, such as after a change of mode: a late answer shows nowhere. */
  let gone = false;
  /** The core's newest answer, the values it is about, or `null` for its result when the call did not reach the tool. */
  let answer = $state.raw<{ key: string; result: EditResult | null } | null>(null);
  const shown = $derived(answer && answer.key === key ? answer : null);
  /** What the core told about the part as it was last made, such as default fits. It stays while the next answer is on its way. */
  let told = $state.raw<EditResult | null>(null);
  /** The field the core refuses. */
  const wrong = $derived(/^values\.(\w+)$/.exec(shown?.result?.error?.field ?? '')?.[1] ?? null);

  /** The field the core refuses where the form does not show it, such as before its first answer. */
  const stray = $derived(wrong !== null && !form?.fields.some((field) => field.id === wrong) ? wrong : null);

  const live = new Coalescer<string>(async (asked) => {
    const filled = await core.read('find_ready_parts', { ready_part: ready, values: JSON.parse(asked) });
    if (gone || menu.sending) return;
    if (filled?.ok === false) {
      answer = { key: asked, result: filled };
      return;
    }
    const answered = filled && readyForm(filled.measure);
    if (answered) {
      form = answered;
      for (const field of answered.fields) if (field.known || field.measure_first) theirs.add(field.id);
    }
    // The ghost follows a drag, so an answer for a position it has left shows too.
    const { tool, input } = untrack(() => readyCall(ready, fresh, JSON.parse(asked), locale()));
    const draft = await core.previewAll([{ tool, input }]);
    if (gone || menu.sending) return;
    if (draft?.preview) menu.draft = draft.preview;
    if (draft?.result.ok) told = draft.result;
    answer = draft && { key: asked, result: draft.result };
  });
  $effect(() => {
    // The ghost follows the fields, the model below them, and the
    // component library, where a size may have been measured meanwhile.
    void core.project?.revision;
    void core.components.components;
    const [asked, sending] = [locked === null && fresh.part !== '' && !taken ? key : null, menu.sending];
    untrack(() => {
      if (sending) return;
      if (asked) {
        live.push(asked);
      } else {
        live.drop();
        menu.draft = null;
      }
    });
  });

  function set(field: ReadyField, text: string): void {
    typed = withAnswer(typed, ready, field.id, text, theirs);
  }

  /** What the field of a length or an angle shows: what the user typed, or the core's own value. */
  function shownText(field: ReadyField): string {
    return typed[field.id] ?? numberText(field);
  }

  /** Where a slider stands. It follows the pointer, not the core's answer for a position it has left. */
  function slidTo(field: ReadyField): number | undefined {
    const text = typed[field.id]?.trim().replace(',', '.');
    return text && Number.isFinite(Number(text)) ? Number(text) : numberOf(field);
  }

  /** What the user reads for the word `word` of `field`. */
  function wordText(field: ReadyField, word: string): string {
    const own = wordKey(word);
    if (own) return t(own);
    const names = namesOf(ready, field.id);
    if (names === 'part') return partName(word);
    if (names === 'steering') return readable(word);
    const component = names === 'component' && core.components.components.find((c) => c.id === word);
    return component ? nameOf(component) : word;
  }

  /** Where the value of a field comes from, when nobody typed it. */
  function sourceText(field: ReadyField): string | null {
    if (typed[field.id]?.trim()) return null;
    if (field.measure_first) return t('ready.measure');
    if (!field.known) return null;
    const of = (names: Names) => form?.fields.find((other) => namesOf(ready, other.id) === names);
    if (of('steering')) return t('ready.known.steering');
    const from = of('part');
    return from ? t('ready.known.part', { part: partName(from.value) }) : t('ready.known.library');
  }

  function close(): void {
    menu.bar = null;
  }

  /** The user's way out. A call under way can no longer be taken back, so the form waits for its answer. */
  function cancel(): void {
    if (!menu.sending) close();
  }

  const canAdd = $derived(form !== null && fresh.part !== '' && !taken && !menu.sending && locked === null);

  async function apply(): Promise<void> {
    if (!canAdd) return;
    const [sent, { part }] = [key, fresh];
    menu.sending = true;
    live.drop();
    const result = await core.edit(call.tool, call.input, t('edit.addPart', { part: called }));
    menu.sending = false;
    if (gone) return;
    if (result?.ok) {
      await core.selectTarget({ part: { part } }, false);
      close();
    } else {
      answer = { key: sent, result };
    }
  }

  // A longer answer takes room from the fields: the one in use stays in sight.
  $effect(() => {
    void [foot, wrong];
    const field = document.activeElement;
    if (field && frame?.contains(field)) field.closest('.field')?.scrollIntoView({ block: 'nearest' });
  });

  $effect.pre(() => {
    const removes = [
      actions.register({ id: 'ready.apply', label: () => 'form.add', palette: false, enabled: () => canAdd, why: () => locked, run: () => void apply() }),
      actions.register({ id: 'ready.cancel', label: () => 'form.cancel', palette: false, enabled: () => !menu.sending, run: cancel }),
      actions.register({ id: 'ready.library', label: () => 'form.library', palette: false, run: () => view.openLibrary(holds) }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  /** The component the part is made for, to open the library at. */
  const holds = $derived.by(() => {
    const field = form?.fields.find((one) => namesOf(ready, one.id) === 'component');
    return field && field.value !== 'none' ? field.value : undefined;
  });

  onMount(() => {
    // Once the gallery or the palette has given its focus back.
    void tick().then(() => frame?.querySelector<HTMLInputElement>('input')?.select());
    return () => {
      gone = true;
      live.drop();
      menu.draft = null;
    };
  });

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing && event.target instanceof HTMLInputElement) {
      event.preventDefault();
      actions.run('ready.apply');
    }
  }
</script>

<ToolPanel title={t(`ready.${ready}`)} oncancel={cancel}>
  <!-- Enter in a field sends the form, as its button does. -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="fields" bind:this={frame} style:--foot="{foot}px" {onkeydown}>
    <div class="field">
      <label for="ready-name">{t('part.name')}</label>
      <div class="value">
        <input id="ready-name" type="text" spellcheck="false" autocomplete="off" maxlength={NAME_MAX} aria-invalid={taken} aria-describedby={taken ? 'ready-name-note' : undefined} bind:value={named} />
      </div>
      {#if taken}<p id="ready-name-note" class="hint bad" role="status">{t('part.taken', { name: called })}</p>{/if}
    </div>
    {#each form?.fields ?? [] as field (field.id)}
      {@const name = t(fieldKey(ready, field.id))}
      {@const slider = sliderOf(field)}
      {@const range = rangeOf(field)}
      {@const source = sourceText(field)}
      {@const bad = wrong === field.id}
      <!-- A component has a long name, so its list takes the whole width. -->
      <div class={['field', namesOf(ready, field.id) === 'component' && 'long']}>
        <label for={`ready-${field.id}`}>{name}</label>
        <div class="value">
          {#if field.options}
            <select
              id={`ready-${field.id}`}
              value={typed[field.id] ?? field.value}
              aria-describedby={bad || source ? `ready-${field.id}-note` : undefined}
              onchange={(event) => set(field, event.currentTarget.value)}
            >
              {#each field.options as word (word)}<option value={word}>{wordText(field, word)}</option>{/each}
            </select>
          {:else}
            <input
              id={`ready-${field.id}`}
              type="text"
              inputmode="decimal"
              spellcheck="false"
              autocomplete="off"
              title={t('form.quantityTitle')}
              aria-invalid={bad}
              aria-describedby={bad || source ? `ready-${field.id}-note` : undefined}
              value={shownText(field)}
              oninput={(event) => set(field, event.currentTarget.value)}
              onblur={() => {
                if (typed[field.id]?.trim() === '') set(field, numberText(field));
              }}
            />
            <span class="unit">{isAngle(field) ? '°' : 'mm'}</span>
          {/if}
        </div>
        {#if slider && range}
          <input
            class="slider"
            type="range"
            min={slider.min}
            max={slider.max}
            step={slider.step}
            value={slidTo(field)}
            aria-label={name}
            aria-valuetext={isAngle(field) ? `${numberText(field)}°` : `${numberText(field)} mm`}
            title={t(isAngle(field) ? 'ready.range.angle' : 'ready.range', { least: String(range[0]), most: String(range[1]) })}
            oninput={(event) => set(field, event.currentTarget.value)}
          />
        {/if}
        {#if bad && shown?.result?.error}
          <p id={`ready-${field.id}-note`} class="hint bad" role="status" title={shown.result.error.message}>{reasonText(shown.result.error)}</p>
        {:else if source}
          <p id={`ready-${field.id}-note`} class={['hint', field.measure_first && 'measure']} title={field.measure_first ? t('ready.measureTitle') : undefined}>{source}</p>
        {/if}
      </div>
    {/each}
    {#if holds !== undefined || form?.fields.some((field) => namesOf(ready, field.id) === 'component')}
      <div class="library"><ActionButton id="ready.library" variant="text" /></div>
    {/if}
    {#if (form?.makes.length ?? 1) > 1}<p class="hint wide">{t('ready.two')}</p>{/if}
    {#if ready === 'front_upright'}<p class="hint wide">{t('ready.left')}</p>{/if}
    {#if ready === 'tyre'}<p class="hint wide">{t('ready.tpu')}</p>{/if}
    {#if told}<EditResultLine result={told} />{/if}
  </div>
  <!-- What stops it stays in sight with the buttons, however far the fields scroll. -->
  <div class="choices" bind:offsetHeight={foot}>
    <div class="answer">
      {#if shown?.result?.error && stray !== null}
        <p class="hint bad" role="status" title={shown.result.error.message}>
          {t('edit.refusedAt', { place: t(fieldKey(ready, stray)), reason: reasonText(shown.result.error) })}
        </p>
      {:else if shown?.result?.ok === false && wrong === null}
        <EditResultLine result={shown.result} />
      {/if}
      {#if shown && !shown.result && core.failure}<Notice failure={core.failure} dismiss={false} />{/if}
      {#if locked}<p class="hint" role="status">{t(locked)}</p>{/if}
    </div>
    <div class="buttons">
      <Working busy={menu.sending} />
      <ActionButton id="ready.cancel" variant="text" tone="secondary" />
      <ActionButton id="ready.apply" variant="text" tone="primary" />
    </div>
  </div>
</ToolPanel>

<style>
  .fields {
    --label: 92px;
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
  .field.long {
    grid-template-columns: minmax(0, 1fr);
  }
  .field > label {
    color: var(--muted);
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
  input[aria-invalid='true'] {
    border-color: var(--bad);
  }
  .field,
  .fields input,
  .fields select {
    scroll-margin-bottom: var(--foot);
  }
  .slider {
    grid-column: 2;
    width: 100%;
    margin: 0;
    accent-color: var(--accent-fill);
  }
  /* As wide for a degree sign as for mm, so the fields end in one line. */
  .unit {
    min-width: 2em;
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
  .hint.measure {
    color: var(--text);
  }
  .hint.bad {
    color: var(--bad);
  }
  .library {
    margin-left: -10px;
  }
  .choices {
    display: flex;
    flex-direction: column;
    gap: 6px;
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
