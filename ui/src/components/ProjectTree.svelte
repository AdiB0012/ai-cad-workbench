<script lang="ts">
  // The project panel: parts with their features, the picked feature's
  // properties, and the parameters (spec section 7). It shows the core's
  // slices as they are. Each part shows its lifecycle status, which the
  // core derives (F-900, AD-14). Each feature shows why it exists, cut to one line,
  // and a screen reader reads that as the option's description (F-207).
  // Click a feature to pick it, double-click to edit it; the arrow keys move
  // the pick within a part. Parts and features go by their names; a
  // double-click on a name, or F2, gives another one (D-03), and the tooltip
  // says the id. Each part says what it is made for (F-800), and
  // its estimated mass for that target once its rebuild is known (F-600). A
  // right-click, or the keyboard's menu key, opens the menu of a feature or
  // a part (F-120). The eye beside each part hides it in the viewport and
  // shows it again, and the button below the eye shows only that part
  // (F-109). "New part" adds an empty one, and its row offers the first
  // shape (F-107). Below the properties, the prints of the part in view
  // (F-903). Print prep has them beside the assistant and folds the tree
  // away below its own list; folded, its actions stay in the palette.
  import { getContext, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import { openRename } from '../lib/rename';
  import { massLine, massTitle } from '../lib/mass';
  import { lifecycleLabel, lifecycleTitle } from '../lib/lifecycle';
  import { openTool } from '../lib/menu/design-bar';
  import type { EditMenu } from '../lib/menu/edit-menu.svelte';
  import ActionButton from './ActionButton.svelte';
  import ExportMenu from './ExportMenu.svelte';
  import Icon from './Icon.svelte';
  import FeatureProperties from './FeatureProperties.svelte';
  import NewPart from './NewPart.svelte';
  import RenameField from './RenameField.svelte';
  import ParameterList from './ParameterList.svelte';
  import PartPrints from './PartPrints.svelte';
  import type { View } from '../lib/view.svelte';
  import TargetLine from './TargetLine.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const menu = getContext<EditMenu>('menu');
  const view = getContext<View>('view');

  let { prints }: {
    /** Whether the prints of the part in view show here. */
    prints: boolean;
  } = $props();

  const folds = $derived(view.mode === 'print');

  // Each part can be selected whole (F-110): an action, so the palette
  // lists it and a key reaches it (NF-20). It is registered before the
  // tree draws the part's button, which looks it up.
  $effect.pre(() => {
    const ids = core.parts.map((part) => part.id);
    const removes = ids.map((id) =>
      actions.register({
        id: `selection.part.${id}`,
        label: () => 'selection.selectPart',
        title: () => 'selection.selectPartTitle',
        params: () => ({ part: partName(id), id }),
        pressed: () => isSelected(id),
        run: () => void core.selectTarget({ part: { part: id } }, false),
      }),
    );
    return () => removes.forEach((remove) => remove());
  });
  // An empty part offers its first shape (F-107).
  $effect.pre(() => {
    const removes = core.parts
      .filter((part) => part.features.length === 0)
      .map(({ id }) =>
        actions.register({
          id: `part.shape.${id}`,
          label: () => 'menu.shape',
          title: () => 'menu.shapePartTitle',
          palette: false,
          enabled: () => actions.get('design.sketch').enabled?.() ?? true,
          why: () => actions.get('design.sketch').why?.() ?? null,
          run: () => void firstShape(id),
        }),
      );
    return () => removes.forEach((remove) => remove());
  });
  let tree = $state<HTMLElement>();

  /** Opens the shape form on `part`, which is selected so the form works on it. */
  async function firstShape(part: string): Promise<void> {
    if (await core.selectTarget({ part: { part } }, false)) openTool({ actions, view, menu }, 'sketch');
  }

  /** A new part is empty, so the next step is its first shape. */
  async function offerShape(part: string): Promise<void> {
    await tick();
    tree?.querySelector<HTMLElement>(`[data-action="${CSS.escape(`part.shape.${part}`)}"]`)?.focus();
  }

  function isPicked(part: string, feature: string): boolean {
    const picked = core.selection;
    return picked?.part === part && picked.feature.id === feature;
  }

  /**
   * The option a part's list reaches with Tab: the picked one, else the
   * first. A pick the core no longer shows, such as a feature an undo took
   * away, counts as none, so the list always keeps a tab stop.
   */
  function reachable(part: string, feature: string, index: number): boolean {
    const picked = core.selection;
    return picked?.part === part ? picked.feature.id === feature : index === 0;
  }

  async function pick(part: string, feature: string): Promise<void> {
    core.select(part, feature);
    await focus(part, feature);
  }

  async function focus(part: string, feature: string): Promise<void> {
    await tick();
    tree?.querySelector<HTMLElement>(`[data-feature="${CSS.escape(`${part}.${feature}`)}"]`)?.focus();
  }

  // The feature the search found and picked (NF-20).
  $effect(() => {
    const want = view.reveal;
    if (want === null || typeof want === 'string' || !('feature' in want)) return;
    untrack(() => {
      view.reveal = null;
      void focus(want.part, want.feature);
    });
  });

  /** Picks a feature for the tool bar's open form too, if it asks for one (F-902). */
  async function choose(part: string, feature: string): Promise<void> {
    await pick(part, feature);
    menu.onfeature?.(part, feature);
  }

  async function edit(part: string, feature: string): Promise<void> {
    await pick(part, feature);
    actions.run('properties.focus');
  }

  function isSelected(part: string): boolean {
    return core.selectedRefs.some((s) => s.kind === 'part' && s.part === part);
  }

  /** Whether the row of a part, or of one of its features, shows the field for another name. */
  function renames(part: string, feature: string | null): boolean {
    return view.renaming?.part === part && view.renaming.feature === feature;
  }

  function rename(event: Event, part: string, feature: string | null): void {
    // Elsewhere in a feature's row a double-click edits it.
    event.stopPropagation();
    openRename(core, view, { part, feature });
  }

  /** F2 on a row renames what the row is about, whatever was picked last. */
  function onrenamekey(event: KeyboardEvent, part: string, feature: string | null): boolean {
    if (event.key !== 'F2' || event.ctrlKey || event.altKey || event.shiftKey || event.metaKey) return false;
    event.preventDefault();
    rename(event, part, feature);
    return true;
  }

  /** A field that is gone gives the focus back to its row. */
  async function focusPart(part: string): Promise<void> {
    await tick();
    tree?.querySelector<HTMLElement>(`[data-action="${CSS.escape(`selection.part.${part}`)}"]`)?.focus();
  }

  // The field belongs to a row that shows: one that is gone, or in a project
  // that closed, is not waited for.
  $effect(() => {
    const target = view.renaming;
    if (!target) return;
    const part = core.parts.find((p) => p.id === target.part);
    if (!part || (target.feature !== null && !part.features.some((f) => f.id === target.feature))) untrack(() => (view.renaming = null));
  });

  /** Where a menu opens: at the pointer, or below the row for the keyboard's menu key. */
  function menuPoint(event: MouseEvent): [number, number] {
    if (event.button === 2) return [event.clientX, event.clientY];
    const row = (event.currentTarget as HTMLElement).getBoundingClientRect();
    return [row.left + 12, row.bottom];
  }

  async function onfeaturemenu(event: MouseEvent, part: string, feature: string): Promise<void> {
    event.preventDefault();
    const at = menuPoint(event);
    await pick(part, feature);
    menu.show('feature', ...at);
  }

  /** The menu of the selection a part belongs to; a part that is not selected is selected first. */
  async function onpartmenu(event: MouseEvent, part: string): Promise<void> {
    event.preventDefault();
    const at = menuPoint(event);
    const ready = isSelected(part) ? Promise.resolve(true) : core.selectTarget({ part: { part } }, false);
    await menu.showOnce(ready, 'selection', ...at);
  }

  function onkeydown(event: KeyboardEvent, part: string, ids: string[], index: number): void {
    if (onrenamekey(event, part, ids[index] ?? null)) return;
    const to = { ArrowDown: index + 1, ArrowUp: index - 1, Home: 0, End: ids.length - 1 }[event.key];
    const target = to === undefined ? undefined : ids[to];
    if (target !== undefined) {
      event.preventDefault();
      void pick(part, target);
    } else if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      if (event.key === 'Enter' && menu.bar === null && isPicked(part, ids[index] ?? '')) {
        void edit(part, ids[index] ?? '');
      } else {
        void choose(part, ids[index] ?? '');
      }
    }
  }
</script>

{#if core.project}
  {#if folds}
    <h3 class="fold">
      <button type="button" aria-expanded={view.treeOpen} aria-controls="project-tree" onclick={() => (view.treeOpen = !view.treeOpen)}>
        <Icon name={view.treeOpen ? 'chevronDown' : 'chevronRight'} size={12} />
        <span class="title">{t('prep.tree')}</span>
        <span>{core.parts.length === 1 ? t('prep.treePart') : t('prep.treeParts', { count: core.parts.length })}</span>
      </button>
    </h3>
  {/if}
  <div id="project-tree" class="tree" hidden={folds && !view.treeOpen} bind:this={tree}>
    <section aria-labelledby="project-parts">
      <header>
        <h3 id="project-parts">{t('project.parts')}</h3>
        <ActionButton id="part.new"><Icon name="plus" size={14} /></ActionButton>
      </header>
      {#if menu.naming}<NewPart oncreated={offerShape} />{/if}
      {#if core.parts.length === 0}
        {#if !menu.naming}<p class="empty">{t('project.noParts')}</p>{/if}
      {:else}
        <ul class="parts">
          {#each core.parts as part (part.id)}
            {@const hidden = view.hidden.has(part.id)}
            <li>
              <div class="row" class:hidden>
                <span class="eye"><ActionButton id={`part.eye.${part.id}`}><Icon name={hidden ? 'eyeOff' : 'eye'} size={14} /></ActionButton></span>
                {#if core.parts.length > 1}<span class="only"><ActionButton id={`part.only.${part.id}`}><Icon name="only" size={14} /></ActionButton></span>{/if}
                {#if renames(part.id, null)}
                  <RenameField target={{ part: part.id, feature: null }} onend={() => void focusPart(part.id)} />
                {:else}
                  <!-- The menu key and F2 reach this from the button inside. -->
                  <!-- svelte-ignore a11y_no_static_element_interactions -->
                  <span
                    class="part"
                    oncontextmenu={(event) => onpartmenu(event, part.id)}
                    ondblclick={(event) => rename(event, part.id, null)}
                    onkeydown={(event) => onrenamekey(event, part.id, null)}
                  ><ActionButton id={`selection.part.${part.id}`} variant="text">{part.name}</ActionButton></span>
                {/if}
                {#if part.made_for?.own}<span class="own">{t('target.own')}</span>{/if}
                <!-- The status goes with the export button, so a narrow panel keeps them side by side. -->
                <ExportMenu part={part.id}>
                  {#snippet lead()}
                    <span class="status" data-status={part.lifecycle.status} title={lifecycleTitle(part.lifecycle, t)}>{lifecycleLabel(part.lifecycle, t)}</span>
                  {/snippet}
                </ExportMenu>
              </div>
              <TargetLine part={part.id} made={part.made_for} place="tree" />
              {#if part.weight}
                <p class="mass" data-mass={part.id} title={massTitle(part.weight, t)}>{massLine(part.weight, t)}</p>
              {/if}
              {#if part.features.length === 0}
                <div class="first"><ActionButton id={`part.shape.${part.id}`} variant="text" tone="secondary" /></div>
              {:else}
                {@const ids = part.features.map((f) => f.id)}
                <ul class="features" role="listbox" aria-label={t('project.featuresOf', { part: part.name })}>
                  {#each part.features as feature, index (feature.id)}
                    {@const why = `why-${part.id}-${feature.id}`}
                    {#if renames(part.id, feature.id)}
                      <li class="renaming" role="none">
                        <RenameField target={{ part: part.id, feature: feature.id }} onend={() => void focus(part.id, feature.id)} />
                        <span class="why">{feature.intent?.text ?? t('intent.missing')}</span>
                      </li>
                    {:else}
                      <li
                        role="option"
                        aria-label={feature.suppressed
                          ? `${feature.name} ${feature.kind} · ${t('feature.suppressedMark')}`
                          : `${feature.name} ${feature.kind}`}
                        aria-describedby={why}
                        aria-selected={isPicked(part.id, feature.id)}
                        tabindex={reachable(part.id, feature.id, index) ? 0 : -1}
                        data-feature={`${part.id}.${feature.id}`}
                        class:suppressed={feature.suppressed}
                        onclick={() => choose(part.id, feature.id)}
                        ondblclick={() => edit(part.id, feature.id)}
                        oncontextmenu={(event) => onfeaturemenu(event, part.id, feature.id)}
                        onkeydown={(event) => onkeydown(event, part.id, ids, index)}
                      >
                        <!-- svelte-ignore a11y_no_static_element_interactions -->
                        <span class="id" title={feature.id} ondblclick={(event) => rename(event, part.id, feature.id)}>{feature.name}</span>
                        <span class="kind">{feature.kind}</span>
                        {#if feature.suppressed}<span class="kind">· {t('feature.suppressedMark')}</span>{/if}
                        {#if feature.intent}
                          <span class="why" id={why} title={feature.intent.text}>{feature.intent.text}</span>
                        {:else}
                          <span class="why missing" id={why}>{t('intent.missing')}</span>
                        {/if}
                      </li>
                    {/if}
                  {/each}
                </ul>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    </section>
    <FeatureProperties />
    {#if prints}<PartPrints />{/if}
    <ParameterList />
  </div>
{:else}
  <p class="empty">{t('project.empty')}</p>
  <div class="start">
    <ActionButton id="project.new" variant="text" />
    <ActionButton id="project.open" variant="text" />
  </div>
{/if}

<style>
  .tree {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .tree[hidden] {
    display: none;
  }
  h3 {
    margin: 0 0 6px;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin: 0 0 6px;
  }
  header h3 {
    margin: 0;
  }
  header :global(.ib) {
    width: 24px;
    height: 24px;
  }
  .first {
    padding: 4px 0 2px;
  }
  .fold button {
    display: flex;
    align-items: center;
    gap: 5px;
    width: 100%;
    padding: 2px 0;
    border: 0;
    background: none;
    font: inherit;
    color: inherit;
    text-align: left;
  }
  .fold .title {
    flex: 1;
  }
  .fold .title + span {
    font-weight: 400;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  /* The eyes stand in the panel's margin, so the names lose little room. */
  .parts > li {
    padding: 3px 0 3px 8px;
  }
  .eye,
  .only {
    position: absolute;
    top: 0;
    left: -20px;
  }
  .eye :global(.ib),
  .only :global(.ib) {
    width: 20px;
    height: 24px;
  }
  .hidden .part,
  .hidden .eye :global(.ib) {
    color: var(--muted);
  }
  /* Below the eye, where it covers nothing at any width: it shows while the
     pointer is on the part or the focus in its row, and while only this
     part shows. */
  .only {
    top: 24px;
    opacity: 0;
  }
  .parts > li:hover .only,
  .row:focus-within .only,
  .only:has(:global([aria-pressed='true'])) {
    opacity: 1;
  }
  .only :global(.ib[aria-pressed='true']) {
    color: var(--accent);
  }
  .row {
    position: relative;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0 6px;
  }
  .part :global(button) {
    font: inherit;
    font-weight: 500;
    color: inherit;
    background: none;
    border: 0;
    padding: 0;
    cursor: pointer;
  }
  .part :global(button[aria-pressed='true']) {
    color: var(--accent);
  }
  .mass {
    margin: 0;
    padding: 0 0 2px;
    font-size: 12px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .own {
    padding: 0 5px;
    border: 1px solid var(--border);
    border-radius: 5px;
    font-size: 11px;
    color: var(--muted);
  }
  /* As the mockups show it: muted text at the row's end (F-900). */
  .status {
    font-size: 12px;
    color: var(--muted);
    white-space: nowrap;
  }
  .features {
    margin: 2px 0 0 6px;
    padding-left: 10px;
    border-left: 1px solid var(--divider);
  }
  .features li {
    padding: 3px 6px;
    border-radius: 6px;
    cursor: default;
  }
  .features li:hover {
    background: var(--hover);
  }
  .features li[aria-selected='true'] {
    background: var(--accent-soft);
  }
  .features li:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .suppressed .id {
    text-decoration: line-through;
    color: var(--muted);
  }
  .kind {
    color: var(--muted);
    font-size: 12px;
  }
  .why {
    display: block;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    color: var(--muted);
    font-size: 12px;
  }
  .why.missing {
    font-style: italic;
  }
  .empty {
    color: var(--muted);
    margin: 0 0 10px;
  }
  .start {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 6px;
  }
  /* Raised buttons on the well, as the mockups' secondary buttons are. */
  .start :global(.tb) {
    height: 32px;
    padding: 0 12px;
    text-align: left;
    font-weight: 500;
    background: var(--card);
    border: 1px solid var(--card-line);
    border-radius: 7px;
    box-shadow: var(--elev-1);
  }
</style>
