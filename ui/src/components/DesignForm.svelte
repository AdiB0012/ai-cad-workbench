<script lang="ts">
  // The form of a button of the Design tool bar (F-101, F-902;
  // docs/architecture.md, "Design tool bar"). It has the fields of the
  // right-click menu's form, and asks for what that one takes from the
  // selection: an edge, a face, a sketch or the features to copy. It is no
  // modal dialog: the view and the project tree stay usable beside it, and a
  // click there fills it.
  import { getContext, onMount, tick, untrack } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { isTextField } from '../lib/keyboard';
  import { pickHint } from '../lib/menu/actions';
  import { DESIGN_TOOLS, lockedBy, type DesignTool, type Way } from '../lib/menu/design-bar';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { barForm, choicesOf, takesPick, targetIn, type AskedField, type ToolForm, type Values } from '../lib/menu/forms';
  import type { View } from '../lib/view.svelte';
  import ToolFields from './ToolFields.svelte';

  let { button }: { button: DesignTool } = $props();

  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');
  const view = getContext<View>('view');

  // The form is made for one button: another button makes another form.
  const ways: readonly Way[] = untrack(() => DESIGN_TOOLS[button]);
  let way = $state.raw<Way>(ways[0]!);
  /** The part the form works on: the one picked last, or the only one. */
  let picked = $state<string | null>(untrack(() => core.partInView?.id ?? null));
  const part = $derived(core.parts.find((p) => p.id === picked) ?? (core.parts.length === 1 ? core.parts[0]! : null));
  let typed = $state.raw<Values>({});
  /** A feature the user picked that the form has no field for. */
  let misfit = $state<string | null>(null);
  let fields = $state<ToolFields>();
  let box = $state<HTMLElement>();
  let partSelect = $state<HTMLSelectElement>();

  const form = $derived(part ? formIn(part.id) : null);
  /** What to do while no part is chosen: a pick in the view that the tool takes chooses its part too. */
  const choose = $derived.by(() => {
    const tool = core.tools.find((offered) => offered.name === way.tool);
    const asks = (tool && barForm(tool, { part: '', body: null, references: [] }, way.group)?.asks) ?? [];
    for (const { kind } of asks) if (kind.kind === 'pick') return pickHint(kind);
    return t('design.pickPart');
  });

  function formIn(id: string): ToolForm | null {
    const at = core.parts.find((p) => p.id === id);
    const tool = core.tools.find((offered) => offered.name === way.tool);
    return at && tool ? barForm(tool, targetIn(at, core.selectedRefs, core.meshes), way.group) : null;
  }

  /** The fields of `form` that hold ids of the part's features. */
  function namesFeatures(form: ToolForm | null): AskedField[] {
    return (form?.asks ?? []).filter(({ kind }) => kind.kind === 'sketch' || kind.kind === 'sketches' || kind.kind === 'features');
  }

  function without(names: string[]): Values {
    return Object.fromEntries(Object.entries(typed).filter(([name]) => !names.includes(name)));
  }

  /** Works on the part `id` from now on. What named features of the one before goes. */
  function goTo(id: string): void {
    if (id === part?.id) return;
    typed = without(namesFeatures(form).map((ask) => ask.name));
    picked = id;
  }

  /** Puts a feature the user picked where the form takes one: a sketch as the outline, or one more to copy. */
  function take(id: string, feature: string, again: boolean): boolean {
    const of = core.parts.find((p) => p.id === id);
    const found = formIn(id);
    const ask = found && namesFeatures(found).find(({ kind }) => choicesOf(kind.kind as 'sketch', found, of).includes(feature));
    if (!found || !ask) return false;
    goTo(id);
    if (ask.kind.kind === 'sketch') {
      typed = { ...typed, [ask.name]: feature };
      return true;
    }
    const had = Array.isArray(typed[ask.name]) ? (typed[ask.name] as string[]) : [];
    const now = had.includes(feature) ? had.filter((f) => f !== feature || !again) : [...had, feature];
    const order = choicesOf('features', found, of);
    typed = { ...typed, [ask.name]: ask.kind.kind === 'features' ? order.filter((f) => now.includes(f)) : now };
    return true;
  }

  /** Puts the focus back into the form after a pick in the view, unless the user went somewhere else. */
  function resume(): void {
    void tick().then(() => {
      if (document.activeElement === document.body || document.activeElement === null) fields?.focus();
    });
  }

  // A pick in the view: the form works on its part, and an axis or a plane
  // that takes it follows it.
  const selection = $derived(JSON.stringify(core.selectedRefs));
  let seen = untrack(() => selection);
  $effect.pre(() => {
    const now = selection;
    untrack(() => {
      if (now === seen) return;
      seen = now;
      misfit = null;
      const parts = [...new Set(core.selectedRefs.map((s) => s.part))];
      if (parts.length !== 1) return;
      goTo(parts[0]!);
      const open = formIn(parts[0]!);
      if (!open) return;
      const followed = open.asks.filter(({ name, kind }) => kind.kind === 'base' && takesPick(open, name));
      typed = without(followed.map((ask) => ask.name));
      if (open.asks.some(({ name, kind }) => (kind.kind === 'pick' || kind.kind === 'base') && takesPick(open, name))) resume();
    });
  });

  // The feature picked in the tree as the form opens is what it is about.
  untrack(() => {
    const feature = core.selection;
    if (feature && feature.part === part?.id) take(feature.part, feature.feature.id, false);
  });

  onMount(() => {
    menu.onfeature = (id, name) => {
      const asks = namesFeatures(form).length > 0;
      misfit = take(id, name, true) || !asks ? null : name;
    };
    return () => (menu.onfeature = null);
  });

  function close(): void {
    menu.bar = null;
  }

  // A click in the view picks for the form, so the focus stays in it: what
  // the user types next is its value, not a shortcut of the view.
  function onmousedown(event: MouseEvent): void {
    if (event.target instanceof HTMLCanvasElement && box?.contains(document.activeElement)) event.preventDefault();
  }

  // Escape leaves the form, also with the focus in the view. In a text field
  // elsewhere the key stays with that field.
  function onkeydown(event: KeyboardEvent): void {
    if (event.key !== 'Escape' || event.isComposing || event.defaultPrevented || view.dialog !== null || menu.open) return;
    if (isTextField(event.target) && !box?.contains(event.target as Node)) return;
    event.preventDefault();
    if (fields) fields.cancel();
    else close();
  }
</script>

<svelte:document {onkeydown} {onmousedown} />

<div class="form" role="dialog" aria-labelledby="design-form-title" bind:this={box}>
  <h2 id="design-form-title">{t(ways.length > 1 && way.group === null ? way.label : `design.${button}`)}</h2>
  <div class="body">
    {#if ways.length > 1}
      <div class="ways" role="radiogroup" aria-label={t('design.kind')}>
        {#each ways as one (one.label)}
          <label class:on={one === way}>
            <input type="radio" name="design-way" checked={one === way} onchange={() => (way = one)} />
            {t(one.label)}
          </label>
        {/each}
      </div>
    {/if}
    {#if core.parts.length > 1 || !part}
      <div class="part">
        <label for="design-part">{t('design.part')}</label>
        <select id="design-part" bind:this={partSelect} value={part?.id ?? ''} onchange={(event) => goTo(event.currentTarget.value)}>
          {#if !part}<option value="">{t('form.choose')}</option>{/if}
          {#each core.parts as { id } (id)}<option value={id}>{id}</option>{/each}
        </select>
      </div>
    {/if}
    {#if form}
      {#if misfit}<p class="misfit" role="status">{t('design.misfit', { feature: misfit })}</p>{/if}
      <ToolFields
        bind:this={fields}
        bind:typed
        {form}
        scope={`design.${button}`}
        locked={lockedBy(core)}
        keepsFocus={() => partSelect !== undefined && document.activeElement === partSelect}
        onclose={close}
      />
    {:else}
      <p class="misfit" role="status">{choose}</p>
    {/if}
  </div>
</div>

<style>
  /* Beside the view tools, below the bar. It scrolls in a low window. */
  .form {
    --label: 84px;
    pointer-events: auto;
    flex: 0 1 auto;
    align-self: flex-start;
    box-sizing: border-box;
    width: min(280px, calc(100% - 48px));
    margin-left: 48px;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 10px;
    box-shadow: var(--elev-2);
  }
  h2 {
    flex: none;
    margin: 0;
    padding: 10px 14px 0;
    font-size: 14px;
    font-weight: 600;
  }
  .body {
    min-height: 0;
    overflow-y: auto;
    padding: 10px 14px 12px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  /* The buttons stay in sight when the fields scroll. */
  .body :global(.choices) {
    position: sticky;
    bottom: -12px;
    margin: -4px 0 -12px;
    padding: 8px 0 12px;
    background: var(--panel);
  }
  .ways {
    display: flex;
    gap: 2px;
    padding: 2px;
    background: var(--sunken);
    border-radius: 7px;
  }
  .ways label {
    position: relative;
    flex: 1;
    padding: 3px 8px;
    border-radius: 5px;
    text-align: center;
    color: var(--muted);
  }
  .ways label.on {
    background: var(--raised);
    color: var(--text);
    box-shadow: var(--elev-1);
  }
  .ways label:focus-within {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  /* The segments show the choice. The radio over each one is for the pointer, the keyboard and screen readers. */
  .ways input {
    position: absolute;
    inset: 0;
    margin: 0;
    opacity: 0;
    cursor: pointer;
  }
  .part {
    display: grid;
    grid-template-columns: var(--label) minmax(0, 1fr);
    align-items: center;
    gap: 2px 10px;
  }
  .part label {
    color: var(--muted);
  }
  select {
    min-width: 0;
    font: inherit;
    padding: 4px 8px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
  .misfit {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
</style>
