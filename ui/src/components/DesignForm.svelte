<script lang="ts">
  // The form of a button of the Design tool bar (F-101, F-902;
  // docs/architecture.md, "Design tool bar"). It has the fields of the
  // right-click menu's form, and asks for what that one takes from the
  // selection: an edge, a face, a sketch or the features to copy. A click
  // in the view or the project tree beside it fills it.
  import { getContext, onMount, tick, untrack } from 'svelte';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { featureName } from '../lib/names.svelte';
  import { pickHint } from '../lib/menu/actions';
  import { DESIGN_TOOLS, lockedBy, type FormTool, type Way } from '../lib/menu/design-bar';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import { barForm, choicesOf, componentPoints, takesPick, targetIn, type AskedField, type ToolForm, type Values } from '../lib/menu/forms';
  import GearPairForm from './GearPairForm.svelte';
  import ToolFields from './ToolFields.svelte';
  import ToolPanel from './ToolPanel.svelte';

  let { button }: { button: FormTool } = $props();

  const core = getContext<CoreState>('core');
  const menu = getContext<EditMenu>('menu');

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
  let gears = $state<GearPairForm>();
  let panel = $state<ToolPanel>();

  /** A pair of gears belongs to no part, and has fields that no schema can ask for (F-410). */
  const pair = $derived(way.tool === 'gear_mesh');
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

  /** Puts a feature the user picked where the form takes one: a sketch as the outline, a component for its holes, or one more to copy. */
  function take(id: string, feature: string, again: boolean): boolean {
    const of = core.parts.find((p) => p.id === id);
    const found = formIn(id);
    // A component gives a hole its places: the mounting holes, or else the shaft.
    const place = found?.asks.find(({ kind }) => kind.kind === 'position' && kind.component);
    const at = componentPoints(of, core.components.components).find((points) => points.feature === feature);
    if (place && at) {
      goTo(id);
      typed = { ...typed, [place.name]: at.word };
      return true;
    }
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

  // The library's "Add to a part…" fills in its component, also in a form
  // that was open with a place already picked (F-404).
  $effect.pre(() => {
    const component = menu.component;
    if (component === null || button !== 'component') return;
    untrack(() => {
      typed = { ...typed, component };
      menu.component = null;
    });
  });

  onMount(() => {
    menu.onfeature = (id, name) => {
      const asks = namesFeatures(form).length > 0;
      misfit = take(id, name, true) || !asks ? null : featureName(id, name);
    };
    return () => (menu.onfeature = null);
  });

  function close(): void {
    menu.bar = null;
  }

  function cancel(): void {
    if (pair) gears?.cancel();
    else if (fields) fields.cancel();
    else close();
  }
</script>

<ToolPanel
  bind:this={panel}
  title={t(ways.length > 1 && way.group === null ? way.label : `design.${button}`)}
  part={part?.id ?? null}
  onpart={pair ? undefined : goTo}
  oncancel={cancel}
>
  {#snippet lead()}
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
  {/snippet}
  {#if pair}
    <GearPairForm bind:this={gears} locked={lockedBy(core)} onclose={close} />
  {:else if form}
    {#if misfit}<p class="misfit" role="status">{t('design.misfit', { feature: misfit })}</p>{/if}
    <ToolFields
      bind:this={fields}
      bind:typed
      {form}
      scope={`design.${button}`}
      locked={lockedBy(core)}
      keepsFocus={() => panel?.choosesPart() ?? false}
      onclose={close}
    />
  {:else}
    <p class="misfit" role="status">{choose}</p>
  {/if}
</ToolPanel>

<style>
  .misfit {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
</style>
