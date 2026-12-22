<script lang="ts">
  // The target picker (F-800): what the project or one part is made for, as
  // a small popover beside the "made for" line that opened it. A part
  // follows the project until it gets a target of its own. The values
  // behind a choice come from the library, and the core pins them (AD-13).
  //
  // `set_target` waits for the user's click (F-209). The picker names what
  // would change, so its Change button is that click.
  import { getContext, tick } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { EditResult } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { chosen, madeForLine, nozzleKey, nozzleLabel, pickOf, targetLine, withPrinter, type TargetPick } from '../lib/target';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';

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
  let sending = $state(false);
  /** The core's refusal, until the next change. */
  let refused = $state<EditResult | null>(null);

  const subject = $derived(view.targetPicker);
  const part = $derived(subject?.part ?? null);
  const project = $derived(core.project?.made_for ?? null);
  const made = $derived(part === null ? project : (core.parts.find((p) => p.id === part)?.made_for ?? null));
  const printer = $derived(core.targets.printers.find((p) => p.id === pick.printer));
  const nozzles = $derived(
    [...(printer?.nozzles ?? [])].sort(
      (a, b) => a.diameter_mm - b.diameter_mm || Number(b.material === 'stainless_steel') - Number(a.material === 'stainless_steel'),
    ),
  );
  const choice = $derived(chosen(pick, core.targets));
  const follows = $derived(part !== null && !made?.own);
  const same = $derived(JSON.stringify(pick) === JSON.stringify(pickOf(made)));
  const changes = $derived(follow ? !follows : choice !== null && (!same || (part !== null && follows)));
  /** The parts that a new default changes too. */
  const followers = $derived(part === null ? core.parts.filter((p) => !p.made_for?.own).map((p) => p.id) : []);

  /** Opens the picker for a part, or for the project; again, closes it. */
  async function open(next: string | null): Promise<void> {
    // From the palette, after it has closed and given its focus back.
    await tick();
    const within = !!box?.contains(document.activeElement);
    if (subject && subject.part === next && !within) {
      close();
      return;
    }
    if (!within) anchor = lineFor(next);
    const now = next === null ? project : (core.parts.find((p) => p.id === next)?.made_for ?? null);
    pick = pickOf(now);
    follow = next !== null && now !== null && !now.own;
    refused = null;
    view.targetPicker = { part: next };
    await tick();
    put();
    box?.querySelector<HTMLElement>('input, select')?.focus();
  }

  /** The line the picker opens at: the one just pressed, else one that shows. */
  function lineFor(next: string | null): HTMLElement | null {
    const id = next === null ? 'target.choose' : `target.choose.${next}`;
    const focused = document.activeElement;
    if (focused instanceof HTMLElement && focused.dataset.targetLine && focused.dataset.action === id) return focused;
    const lines = [...document.querySelectorAll<HTMLElement>('[data-target-line]')];
    return lines.find((line) => line.dataset.action === id) ?? lines[0] ?? null;
  }

  /** Puts the picker above its line, or below it for want of room, inside the window. */
  function put(): void {
    if (!box) return;
    const edge = 4;
    const at = anchor?.isConnected ? anchor.getBoundingClientRect() : { left: edge, top: edge, bottom: edge };
    const [width, height] = [box.offsetWidth, box.offsetHeight];
    const above = at.top - height - 6;
    const below = Math.min(at.bottom + 6, window.innerHeight - height - edge);
    place = {
      left: Math.max(edge, Math.min(at.left, window.innerWidth - width - edge)),
      top: Math.max(edge, above >= edge ? above : below),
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
    refused = null;
  }

  function choosePrinter(id: string): void {
    const next = core.targets.printers.find((p) => p.id === id);
    if (next) choose(withPrinter(pick, next));
  }

  function setFollow(on: boolean): void {
    follow = on;
    refused = null;
    if (on) pick = pickOf(project);
  }

  async function apply(): Promise<void> {
    if (!changes || sending) return;
    let input: Record<string, unknown>;
    let label: string;
    if (part !== null && follow) {
      input = { part, follow_default: true };
      label = t('edit.followTarget', { part });
    } else if (choice) {
      const line = targetLine(choice.target, t);
      input = part === null ? choice.input : { part, ...choice.input };
      label = part === null ? t('edit.setTarget', { line }) : t('edit.setTargetOf', { part, line });
    } else {
      return;
    }
    sending = true;
    const result = await core.edit('set_target', input, label, { confirmed: true });
    sending = false;
    // A command that failed shows in the notice; a refusal shows here.
    if (result?.ok) close();
    else refused = result;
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
          params: () => ({ part: id }),
          run: () => void open(id),
        }),
      ),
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

  // A project that closed, or a part that went, takes its picker with it.
  $effect(() => {
    if (subject && (!core.project || (part !== null && !core.parts.some((p) => p.id === part)))) {
      view.targetPicker = null;
    }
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

<svelte:document onpointerdown={onoutside} onfocusin={onoutside} {onkeydown} />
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
    <h3 id="target-picker">{part === null ? t('target.ofProject') : t('target.ofPart', { part })}</h3>
    {#if made?.error}<p class="bad">{t('target.broken', { reason: made.error })}</p>{/if}
    {#if part !== null}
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
    {#if followers.length > 0}
      <p class="note">{t('target.followers', { parts: followers.join(', ') })}</p>
    {/if}
    {#if refused}<EditResultLine result={refused} />{/if}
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
  .buttons {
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
