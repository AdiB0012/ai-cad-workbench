<script lang="ts">
  // The target picker (F-800): what the project or one part is made for, as
  // a small popover beside the "made for" line that opened it. A part
  // follows the project until it gets a target of its own. The values
  // behind a choice come from the library, and the core pins them (AD-13).
  //
  // `set_target` waits for the user's click (F-209). The picker names what
  // would change, so its Change button is that click. A part the user buys,
  // such as a steel rod, is made for nothing, and the picker says so
  // (F-404).
  import { getContext, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { EditResult, MadeFor } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { kernelBroke } from '../lib/failure';
  import { partName, partNames } from '../lib/names.svelte';
  import { buyCall, canBuy } from '../lib/not-printed';
  import { partShown } from '../lib/print-prep';
  import { openedPart } from '../lib/project-tree';
  import { reasonText } from '../lib/refusal';
  import {
    chosen,
    madeForLine,
    nozzleKey,
    nozzleLabel,
    pickOf,
    startOf,
    targetLine,
    withPrinter,
    type TargetPick,
  } from '../lib/target';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import FilamentAdvice from './FilamentAdvice.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');

  /** The line the picker opened at, which gets the focus back. */
  let anchor: HTMLElement | null = null;
  let box = $state<HTMLElement>();
  let place = $state({ left: 0, top: 0 });

  let pick = $state<TargetPick>(pickOf(null));
  /** The part follows the project's default. */
  let follow = $state(false);
  /** The part's own choices while "Same as the project" is ticked, for when it is not again. */
  let unfollowed: TargetPick | null = null;
  /** The user buys the part, so nobody prints it. */
  let buys = $state(false);
  let sending = $state(false);
  /** Whether it helps to choose the filament (F-502). */
  let advising = $state(false);
  /** The core's refusal, or the warnings of a change that worked, until the next choice. */
  let answer = $state<EditResult | null>(null);
  /** The project and the targets the choices started from. */
  let start = { folder: '', targets: '' };

  const subject = $derived(view.targetPicker);
  const part = $derived(subject?.part ?? null);
  const project = $derived(core.project?.made_for ?? null);
  const made = $derived(madeFor(part));
  const shown = $derived(core.parts.find((p) => p.id === part) ?? null);
  const bought = $derived(shown?.not_printed ?? false);
  const folder = $derived(core.project?.folder ?? '');
  const targets = $derived(JSON.stringify([project, made, bought]));
  const printer = $derived(core.targets.printers.find((p) => p.id === pick.printer));
  const nozzles = $derived(
    [...(printer?.nozzles ?? [])].sort(
      (a, b) => a.diameter_mm - b.diameter_mm || Number(b.material === 'stainless_steel') - Number(a.material === 'stainless_steel'),
    ),
  );
  const choice = $derived(chosen(pick, core.targets));
  const follows = $derived(part !== null && !made?.own);
  const same = $derived(JSON.stringify(pick) === JSON.stringify(pickOf(made)));
  /** The choices of what it is made for are others than before. */
  const retargets = $derived(follow ? !follows : choice !== null && (!same || !made?.target || follows));
  const changes = $derived(buys ? !bought : bought || retargets);
  /** The parts that a new default changes too. */
  const followers = $derived(part === null ? core.parts.filter((p) => !p.made_for?.own && !p.not_printed).map((p) => p.id) : []);

  function madeFor(id: string | null): MadeFor | null {
    return id === null ? project : (core.parts.find((p) => p.id === id)?.made_for ?? null);
  }

  /** Starts the choices at what the model holds. */
  function restart(): void {
    pick = startOf(made, core.targets);
    follow = part !== null && made !== null && !made.own;
    buys = bought;
    unfollowed = null;
    answer = null;
    start = { folder, targets };
  }

  /** Shows the help with the filament, or hides it; opens the picker first, for the part in view or the one the tree has open. */
  async function advise(): Promise<void> {
    if (subject) {
      advising = !advising;
      return;
    }
    await open((partShown(core, view) ?? openedPart(core, view))?.id ?? null);
    advising = true;
    await tick();
    box?.querySelector<HTMLElement>('.needs input')?.focus();
  }

  /** Opens the picker for a part, or for the project; again, closes it. */
  async function open(next: string | null): Promise<void> {
    // It opens at a line of the workspace, so the project plan gives way (F-901).
    view.planOpen = false;
    // From the palette, after it has closed and given its focus back.
    await tick();
    const within = !!box?.contains(document.activeElement);
    if (subject && subject.part === next && !within) {
      close();
      return;
    }
    if (!within) anchor = lineFor(next);
    view.targetPicker = { part: next };
    advising = false;
    restart();
    await tick();
    anchor?.scrollIntoView({ block: 'nearest' });
    put();
    // What it is made for comes first. A part that is bought has only the switch.
    const first = box?.querySelector<HTMLElement>('input:not(:disabled, [data-choice="bought"]), select:not(:disabled)');
    (first ?? box?.querySelector<HTMLElement>('input'))?.focus({ preventScroll: true });
  }

  /**
   * The line the picker opens at: the one just pressed, or Print prep's
   * button for it, else its own line where that shows. The project tree has
   * a line for the open part only: any other part's picker opens at the
   * line over the model.
   */
  function lineFor(next: string | null): HTMLElement | null {
    const id = next === null ? 'target.choose' : `target.choose.${next}`;
    const focused = document.activeElement;
    if (focused instanceof HTMLElement) {
      const { action, targetLine } = focused.dataset;
      if ((targetLine && action === id) || action === 'prep.target') return focused;
    }
    const lines = [...document.querySelectorAll<HTMLElement>('[data-target-line]')].filter(shows);
    return lines.find((line) => line.dataset.action === id) ?? lines.find((line) => line.dataset.targetLine === 'viewport') ?? null;
  }

  /** Whether an element has a place in the window: one in a folded section has none. */
  function shows(element: HTMLElement): boolean {
    return element.getClientRects().length > 0;
  }

  /**
   * Puts the picker above its line, or below it for want of room, inside
   * the window. A line that went, as with a hidden panel, gives way to
   * another one.
   */
  function put(): void {
    if (!box) return;
    if (!anchor || !shows(anchor)) anchor = lineFor(part);
    const edge = 4;
    const at = anchor?.getBoundingClientRect() ?? { left: edge, top: edge, bottom: edge };
    const [width, height] = [box.offsetWidth, box.offsetHeight];
    const above = at.top - height - 6;
    const inside = (from: number, size: number, room: number) => Math.max(edge, Math.min(from, room - size - edge));
    place = {
      left: inside(at.left, width, window.innerWidth),
      top: inside(above >= edge ? above : at.bottom + 6, height, window.innerHeight),
    };
  }

  function close(): void {
    if (!subject) return;
    view.targetPicker = null;
    if (anchor?.isConnected) anchor.focus();
  }

  /** A choice gives the part a target of its own. */
  function choose(next: Partial<TargetPick>): void {
    pick = { ...pick, ...next };
    follow = false;
    answer = null;
  }

  function choosePrinter(id: string): void {
    const next = core.targets.printers.find((p) => p.id === id);
    if (next) choose(withPrinter(pick, next));
  }

  function setFollow(on: boolean): void {
    follow = on;
    answer = null;
    if (on) {
      unfollowed = pick;
      pick = startOf(project, core.targets);
    } else if (unfollowed) {
      pick = unfollowed;
    }
  }

  function setBuys(on: boolean): void {
    buys = on;
    answer = null;
  }

  async function apply(): Promise<void> {
    if (!changes || sending) return;
    let input: Record<string, unknown>;
    let label: string;
    if (part !== null && (buys || (bought && !retargets))) {
      ({ input, label } = buyCall(part, buys));
    } else if (part !== null && follow) {
      input = { part, follow_default: true };
      label = t('edit.followTarget', { part: partName(part) });
    } else if (choice) {
      const line = targetLine(choice.target, t);
      input = part === null ? choice.input : { part, ...choice.input };
      label = part === null ? t('edit.setTarget', { line }) : t('edit.setTargetOf', { part: partName(part), line });
    } else {
      return;
    }
    // Other choices for a part that was bought print it again.
    if (bought && !buys) input = { ...input, bought: false };
    const mine = view.targetPicker;
    sending = true;
    const result = await core.edit('set_target', input, label, true);
    sending = false;
    // A command that failed shows in the notice.
    if (!result) return;
    // F-805: the Checks tab says what the change did to the parts.
    if (core.targetChange && core.targetChange.revision === core.project?.revision) view.show('targetChange');
    if (view.targetPicker !== mine) {
      // The user went on while the core worked: the picker that is open now
      // is another one, and a refusal shows in the notice too.
      if (result.error) core.failure = { code: kernelBroke(result.error) ? 'refused' : 'edit_refused', detail: reasonText(result.error) };
      return;
    }
    // Each part on a default fit table would warn here (ACW-82 flags them).
    const warnings = result.warnings.filter((w) => w.code !== 'FIT_UNCALIBRATED');
    if (result.ok && warnings.length === 0) {
      close();
      return;
    }
    if (result.ok) restart();
    answer = { ...result, warnings };
  }

  // Each part's target is an action, so the palette lists it (NF-20). They
  // are registered before the lines draw, which look them up.
  $effect.pre(() => {
    const ids = core.project ? core.parts.map((p) => p.id) : [];
    const removes = [
      actions.register({
        id: 'target.choose',
        label: () => 'target.choose',
        enabled: () => core.project !== null,
        run: () => void open(null),
      }),
      ...ids.map((id) =>
        actions.register({
          id: `target.choose.${id}`,
          label: () => 'target.chooseOf',
          params: () => ({ part: partName(id) }),
          run: () => void open(id),
        }),
      ),
      actions.register({
        id: 'target.advise',
        label: () => 'target.advise',
        pressed: () => subject !== null && advising,
        enabled: () => core.project !== null,
        run: () => void advise(),
      }),
      actions.register({
        id: 'target.apply',
        label: () => 'target.apply',
        title: () => 'target.applyTitle',
        palette: false,
        enabled: () => changes && !sending,
        run: () => void apply(),
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  // Another project, or a part that went, closes the picker. Where the
  // model's targets changed under it, as after an undo, it starts again:
  // its choices never come from an older model.
  $effect(() => {
    if (!subject) return;
    const gone = part !== null && !core.parts.some((p) => p.id === part);
    if (gone || folder !== start.folder) view.targetPicker = null;
    else if (targets !== start.targets) untrack(restart);
  });

  // The picker stays beside its line when it grows, or the panels change.
  $effect(() => {
    if (!box) return;
    const observer = new ResizeObserver(put);
    observer.observe(box);
    return () => observer.disconnect();
  });
  $effect(() => {
    // Read, so that a change to a panel runs this again.
    void [{ ...view.panels }, { ...view.sizes }];
    if (subject) void tick().then(put);
  });

  // A click or a focus outside closes the picker.
  function onoutside(event: Event): void {
    if (!subject) return;
    const target = event.target as Node | null;
    if (target && (box?.contains(target) || anchor?.contains(target))) return;
    view.targetPicker = null;
  }

  function onkeydown(event: KeyboardEvent): void {
    if (!subject || event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    close();
  }
</script>

<svelte:document onpointerdown={onoutside} onfocusin={onoutside} onscrollcapture={put} {onkeydown} />
<svelte:window onresize={put} />

{#if subject}
  <div
    bind:this={box}
    class="picker"
    role="dialog"
    aria-labelledby="target-picker"
    style:left={`${place.left}px`}
    style:top={`${place.top}px`}
  >
    <h3 id="target-picker">{part === null ? t('target.ofProject') : t('target.ofPart', { part: partName(part) })}</h3>
    {#if made?.error && !buys}<p class="bad">{t('target.broken', { reason: made.error })}</p>{/if}
    {#if shown && canBuy(shown)}
      <label class="follow">
        <input type="checkbox" checked={buys} data-choice="bought" onchange={(event) => setBuys(event.currentTarget.checked)} />
        <span>
          {t('part.buy')}
          <span class="note">{t('target.boughtNote')}</span>
        </span>
      </label>
    {/if}
    {#if part !== null && !buys}
      <label class="follow">
        <input
          type="checkbox"
          checked={follow}
          disabled={project === null}
          onchange={(event) => setFollow(event.currentTarget.checked)}
        />
        <span>
          {t('target.follow')}
          <span class="note">{project ? madeForLine(project, t) : t('target.none')}</span>
        </span>
      </label>
    {/if}
    {#if !buys}
      <div class="fields">
        <label for="target-printer">{t('target.printer')}</label>
        <select id="target-printer" value={pick.printer} onchange={(event) => choosePrinter(event.currentTarget.value)}>
          {#if !printer}<option value="" disabled>{t('target.pick')}</option>{/if}
          {#each core.targets.printers as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
        </select>
        <label for="target-nozzle">{t('target.nozzleField')}</label>
        <select
          id="target-nozzle"
          value={pick.nozzle}
          disabled={!printer}
          onchange={(event) => choose({ nozzle: event.currentTarget.value })}
        >
          {#each nozzles as n (nozzleKey(n))}
            <option value={nozzleKey(n)}>{nozzleLabel(n.diameter_mm, n.material, t)}</option>
          {/each}
        </select>
        <label for="target-material">{t('target.material')}</label>
        <select
          id="target-material"
          value={pick.material}
          onchange={(event) => choose({ material: event.currentTarget.value })}
        >
          {#if pick.material === ''}<option value="" disabled>{t('target.pick')}</option>{/if}
          {#each core.targets.materials as m (m.id)}<option value={m.id}>{m.name}</option>{/each}
        </select>
        <div class="advise"><ActionButton id="target.advise" variant="text" /></div>
        <label for="target-plate">{t('target.plate')}</label>
        <select
          id="target-plate"
          value={pick.plate}
          disabled={!printer}
          onchange={(event) => choose({ plate: event.currentTarget.value })}
        >
          {#each printer?.plates ?? [] as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
        </select>
      </div>
    {/if}
    {#if advising && !buys}
      {#key part}<FilamentAdvice {part} {pick} onpick={(material) => choose({ material })} />{/key}
    {/if}
    {#if followers.length > 0}
      <p class="note">{t('target.followers', { parts: partNames(followers).join(', ') })}</p>
    {/if}
    {#if answer}<EditResultLine result={answer} />{/if}
    <div class="buttons">
      {#if part !== null}<ActionButton id="target.choose" variant="text">{t('target.chooseProject')}</ActionButton>{/if}
      <ActionButton id="target.apply" variant="text" tone="primary" />
    </div>
  </div>
{/if}

<style>
  /* A small card beside its line, as the model menu is. */
  .picker {
    position: fixed;
    z-index: 20;
    box-sizing: border-box;
    width: 320px;
    max-width: calc(100vw - 8px);
    max-height: calc(100vh - 8px);
    overflow-y: auto;
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    border: 1px solid var(--card-line);
    border-radius: 10px;
    background: var(--card);
    box-shadow:
      var(--elev-2),
      0 10px 30px var(--shadow);
    font-size: 12px;
  }
  h3 {
    margin: 0;
    font-size: 12px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .follow {
    display: flex;
    align-items: flex-start;
    gap: 8px;
  }
  .follow input {
    margin: 1px 0 0;
    accent-color: var(--accent);
  }
  .follow .note {
    display: block;
  }
  .note {
    color: var(--muted);
  }
  .bad {
    color: var(--bad);
  }
  .fields {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    align-items: center;
    gap: 6px 10px;
  }
  .fields label {
    color: var(--muted);
  }
  select {
    width: 100%;
    box-sizing: border-box;
    font: inherit;
    color: var(--text);
    padding: 4px 6px;
    background: var(--card);
    border: 1px solid var(--input-border);
    border-radius: 6px;
  }
  select:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  /* Under the list of materials it helps to choose from. */
  .advise {
    grid-column: 2;
    margin: -4px 0 0 -6px;
  }
  .advise :global(.tb) {
    padding: 2px 6px;
    color: var(--accent);
  }
  /* The answer can be long, so what sets it stays in sight. */
  .buttons {
    position: sticky;
    bottom: -12px;
    margin: 0 -12px -12px;
    padding: 8px 12px 12px;
    background: var(--card);
    display: flex;
    justify-content: flex-end;
    align-items: center;
    gap: 8px;
  }
  .buttons :global(.tb:not(.btn)) {
    margin-right: auto;
    padding: 4px 6px;
    margin-left: -6px;
    color: var(--muted);
  }
</style>
