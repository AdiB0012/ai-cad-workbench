<script lang="ts">
  // The parts of the project, one line each: the name and the lifecycle
  // status, which the core derives (F-900, AD-14). One part is open: the one
  // last in view. Below its line stand what it is made for (F-800), its
  // estimated mass for that target once its rebuild is known (F-600), the
  // buttons that show it alone, open it in the slicer and export it
  // (F-109, F-509, F-702), and what the slicer says it takes to print
  // (F-510). So a project with many parts stays a short list.
  // A click selects a part (F-110); a double-click, or F2, gives it another
  // name (D-03), and the tooltip says its id. A right-click, or the
  // keyboard's menu key, opens its menu (F-120). The eye at the start of a
  // line hides the part in the viewport and shows it again: it shows on the
  // open part, at a hidden one, and under the pointer. "New part" adds an
  // empty one, which offers its first shape (F-107). The button beside it
  // opens the ready-made parts to start from (ACW-150). A mirrored part says
  // whose image it is, and its original which part follows it (F-101). The
  // pieces of a split part stand below it, each with a line of its own, and
  // so do the pins and keys that join them (F-803).
  import { getContext, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { lifecycleLines, lifecycleTitle } from '../lib/lifecycle';
  import { massLine, massTitle } from '../lib/mass';
  import { openTool } from '../lib/menu/design-bar';
  import { showPartMenu, type EditMenu } from '../lib/menu/edit-menu.svelte';
  import { canMirror, imagesOf } from '../lib/menu/mirror';
  import { partName } from '../lib/names.svelte';
  import { inPieces, listedParts, printedFor, wholeParts } from '../lib/pieces';
  import { openedPart } from '../lib/project-tree';
  import { instead, keptFiles, notMadeTitle } from '../lib/references';
  import { openRename } from '../lib/rename';
  import { keepInSight } from '../lib/reveal';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import ExportAnswer from './ExportAnswer.svelte';
  import ExportMenu from './ExportMenu.svelte';
  import Icon from './Icon.svelte';
  import NewPart from './NewPart.svelte';
  import RenameField from './RenameField.svelte';
  import SliceFacts from './SliceFacts.svelte';
  import SplitAnswer from './SplitAnswer.svelte';
  import TargetLine from './TargetLine.svelte';
  import TreeSection from './TreeSection.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const menu = getContext<EditMenu>('menu');
  const view = getContext<View>('view');

  const opened = $derived(openedPart(core, view)?.id);
  let list = $state<HTMLElement>();

  // Each part can be selected whole (F-110): an action, so the palette
  // lists it and a key reaches it (NF-20). It is registered before the
  // list draws the part's button, which looks it up.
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

  // The part that opens, such as one clicked in the view, comes into sight
  // among many. It waits for its details, which come with it.
  $effect(() => {
    if (opened !== undefined) void show(opened);
  });
  // So does what an export says, below the line of its part.
  $effect(() => {
    const part = core.exported?.part ?? core.exporting;
    if (part) void show(part, '[role="status"]');
  });
  // So do the pieces of a part that was split, as far as there is room below
  // it. They may come a moment after the answer, and an answer counts once.
  let answered: unknown = null;
  $effect(() => {
    const { answer } = core;
    if (answer?.tool !== 'split_part' || !answer.result?.ok || answer === answered) return;
    const whole = (answer.input as { part: string }).part;
    const last = printedFor(core.parts, whole).at(-1);
    if (!last) return;
    answered = answer;
    void show(last.id).then(() => show(whole));
  });

  /** Scrolls the list to a part's line and what stands below it. Where that is too much, it scrolls to `most`. */
  async function show(part: string, most?: string): Promise<void> {
    const rows = list;
    if (!rows || view.closed.has('parts')) return;
    await tick();
    const row = rows.querySelector<HTMLElement>(`[data-part="${CSS.escape(part)}"]`);
    if (!row) return;
    keepInSight(rows, row);
    const said = most && row.querySelector<HTMLElement>(most);
    if (said) keepInSight(rows, said);
  }

  function button(action: string): HTMLElement | null | undefined {
    return list?.querySelector<HTMLElement>(`[data-action="${CSS.escape(action)}"]`);
  }

  /** Opens the shape form on `part`, which is selected so the form works on it. */
  async function firstShape(part: string): Promise<void> {
    if (await core.selectTarget({ part: { part } }, false)) openTool({ actions, view, menu }, 'sketch');
  }

  /** A new part is empty, so the next step is its first shape. */
  async function offerShape(part: string): Promise<void> {
    await tick();
    button(`part.shape.${part}`)?.focus();
  }

  /** A field that is gone gives the focus back to its row. */
  async function focusPart(part: string): Promise<void> {
    await tick();
    button(`selection.part.${part}`)?.focus();
  }

  function isSelected(part: string): boolean {
    return core.selectedRefs.some((s) => s.kind === 'part' && s.part === part);
  }

  /** F2 on a line renames its part, whatever was picked last. */
  function onkeydown(event: KeyboardEvent, part: string): void {
    if (event.key !== 'F2' || event.ctrlKey || event.altKey || event.shiftKey || event.metaKey) return;
    event.preventDefault();
    openRename(core, view, { part, feature: null });
  }
</script>

<TreeSection section="parts" count={wholeParts(core.parts).length}>
  {#snippet extra()}
    <ActionButton id="part.ready"><Icon name="ready" size={14} /></ActionButton>
    <ActionButton id="part.new"><Icon name="plus" size={14} /></ActionButton>
  {/snippet}
  {#if menu.naming}<NewPart oncreated={offerShape} />{/if}
  {#if core.parts.length === 0}
    {#if !menu.naming}
      <p class="empty">{t('project.noParts')}</p>
      <div class="start"><ActionButton id="part.ready" variant="text">{t('project.startReady')}</ActionButton></div>
    {/if}
  {:else}
    <ul class="parts" bind:this={list}>
      {#each listedParts(core.parts) as part (part.id)}
        {@const hidden = view.hidden.has(part.id)}
        {@const said = instead(part)}
        <li class:hidden class:opened={part.id === opened} class:piece={part.piece !== undefined} data-part={part.id}>
          <div class="row">
            <span class="eye"><ActionButton id={`part.eye.${part.id}`}><Icon name={hidden ? 'eyeOff' : 'eye'} size={14} /></ActionButton></span>
            {#if view.renaming?.part === part.id && view.renaming.feature === null}
              <span class="renaming"><RenameField target={{ part: part.id, feature: null }} onend={() => void focusPart(part.id)} /></span>
            {:else}
              <!-- The keyboard reaches all of this from the button inside: a click on the status selects the part too. -->
              <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
              <span
                class="part"
                onclick={(event) => event.target instanceof HTMLElement && !event.target.closest('button') && actions.run(`selection.part.${part.id}`)}
                oncontextmenu={(event) => void showPartMenu(core, menu, event, part.id)}
                ondblclick={() => openRename(core, view, { part: part.id, feature: null })}
                onkeydown={(event) => onkeydown(event, part.id)}
              >
                <ActionButton id={`selection.part.${part.id}`} variant="text">{part.name}</ActionButton>
                {#if said}
                  <span class="status" data-status="reference" title={t(notMadeTitle(part))}>{t(said)}</span>
                {:else}
                  <span class="status" data-status={part.lifecycle.status} title={lifecycleTitle(part.lifecycle, t)}>{lifecycleLines(part.lifecycle, t)}</span>
                {/if}
              </span>
            {/if}
          </div>
          {#if part.id === opened}
            <div class="details" role="group" aria-label={t('tree.detailsOf', { part: part.name })}>
              <TargetLine part={part.id} made={part.made_for} bought={part.not_printed} place="tree" />
              {#if part.made_for?.own && !part.not_printed}<span class="own">{t('target.own')}</span>{/if}
              {#if part.follows}<div class="pair"><ActionButton id={`mirror.original.${part.id}`} variant="text" /></div>{/if}
              {#each imagesOf(core.parts, part.id) as image (image.id)}
                <div class="pair"><ActionButton id={`mirror.image.${image.id}`} variant="text" /></div>
              {/each}
              {#if part.piece}<div class="pair"><ActionButton id={`split.of.${part.id}`} variant="text" /></div>{/if}
              {#if inPieces(part)}
                <div class="pair split">
                  <ActionButton id={`split.show.${part.id}`} variant="text" />
                  <ActionButton id={`split.cuts.${part.id}`} variant="text" />
                  <ActionButton id={`split.run.${part.id}`} variant="text" />
                  <ActionButton id={`split.whole.${part.id}`} variant="text" />
                </div>
              {/if}
              {#if !part.piece}<SplitAnswer part={part.id} listed />{/if}
              <div class="facts">
                {#if part.weight}
                  <p class="mass" data-mass={part.id} title={`${massLine(part.weight, t)}\n${massTitle(part.weight, t)}`}>{massLine(part.weight, t)}</p>
                {:else if part.features.length === 0}
                  <ActionButton id={`part.shape.${part.id}`} variant="text" tone="secondary" />
                {/if}
                <ExportMenu part={part.id}>
                  {#snippet lead()}
                    {#if canMirror(part)}<span class="only"><ActionButton id={`mirror.open.${part.id}`}><Icon name="mirror" size={14} /></ActionButton></span>{/if}
                    {#if core.parts.length > 1}<span class="only"><ActionButton id={`part.only.${part.id}`}><Icon name="only" size={14} /></ActionButton></span>{/if}
                  {/snippet}
                </ExportMenu>
              </div>
              {#each keptFiles(core, part.id) as { file, name } (file)}
                <!-- F-709: said before an export, not after it. -->
                <p class="kept" role="note">{t('reference.exportNote', { file: name })}</p>
              {/each}
              {#if !inPieces(part)}<SliceFacts part={part.id} place="tree" />{/if}
            </div>
          {:else}
            <!-- An export the palette started says how it went, whichever part is open. -->
            <div class="details"><ExportAnswer part={part.id} /></div>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</TreeSection>

<style>
  /* A long list scrolls by itself, so the sections below stay near. */
  .parts {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 35vh;
    overflow-y: auto;
  }
  .row {
    position: relative;
  }
  /* The status takes the room it needs, the name the rest, but never less
     than a few letters: in a narrow panel the status breaks once more. */
  .part {
    display: grid;
    grid-template-columns: minmax(4.5em, 1fr) auto;
    align-items: center;
    gap: 8px;
    min-height: 28px;
    /* The eye has the space before the name. */
    padding: 0 8px 0 22px;
    border-radius: 6px;
    cursor: default;
  }
  .part:hover {
    background: var(--hover);
  }
  .part:has(:global([aria-pressed='true'])) {
    background: var(--accent-soft);
  }
  .part :global(.tb) {
    min-width: 0;
    min-height: 28px;
    padding: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    text-align: left;
    background: none;
  }
  /* The whole line lights up under the pointer, not the name alone. */
  .part :global(.tb:hover:not(:disabled)) {
    background: none;
  }
  .part :global(.tb:focus-visible) {
    outline-offset: -2px;
  }
  .opened .part :global(.tb) {
    font-weight: 500;
  }
  .renaming {
    display: block;
    padding: 2px 8px 2px 22px;
  }
  /* As the mockups show it: muted text at the row's end (F-900). */
  .status {
    /* Its text says where a line ends (`lifecycleLines`). */
    white-space: pre-wrap;
    padding: 4px 0;
    font-size: 12px;
    line-height: 1.35;
    text-align: right;
    color: var(--muted);
  }
  /* The eye stands in the space before the names. */
  .eye {
    position: absolute;
    top: 2px;
    left: 0;
    z-index: 1;
    opacity: 0;
  }
  .row:hover .eye,
  .row:focus-within .eye,
  .opened .eye,
  .hidden .eye {
    opacity: 1;
  }
  .eye :global(.ib) {
    width: 20px;
    height: 24px;
  }
  .hidden .part :global(.tb) {
    color: var(--muted);
  }
  .details {
    padding: 0 8px 0 22px;
  }
  .opened .details {
    padding-bottom: 6px;
  }
  /* The other part of a mirrored pair, a click away. */
  .pair :global(.tb) {
    max-width: 100%;
    min-height: 22px;
    padding: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12px;
    color: var(--accent);
  }
  /* The pieces of a part stand a step in from it. */
  .piece .part {
    padding-left: 36px;
  }
  .piece .renaming {
    padding-left: 36px;
  }
  .piece .details {
    padding-left: 36px;
  }
  .split {
    display: flex;
    flex-wrap: wrap;
    gap: 0 12px;
  }
  .split :global(.tb[aria-pressed='true']) {
    font-weight: 600;
  }
  .own {
    display: inline-block;
    margin: 0 0 2px;
    padding: 0 5px;
    border: 1px solid var(--border);
    border-radius: 5px;
    font-size: 11px;
    color: var(--muted);
  }
  /* The mass and the part's buttons; what an export says takes the lines below. */
  .facts {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 6px;
  }
  .mass {
    flex: 1 1 0;
    min-width: 0;
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* The last icon ends where the lines above do. */
  .facts :global(.end) {
    margin-right: -5px;
  }
  .kept {
    margin: 2px 0;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .only :global(.ib) {
    width: 24px;
    height: 24px;
  }
  .only :global(.ib[aria-pressed='true']) {
    color: var(--accent);
  }
  .empty {
    margin: 0;
    padding: 4px 8px 4px 22px;
    font-size: 12px;
    color: var(--muted);
  }
</style>
