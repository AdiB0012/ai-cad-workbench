<script lang="ts">
  // A part's export (F-702): the button in its row of the project tree opens
  // a small menu with the formats, and the 3MF for the slicer on its
  // target's plate (F-509). A pick writes the part to the project's exports/
  // folder, and a line under the row names the file or says why there is
  // none. The core names the file and picks no other place. For the slicer,
  // the line also says what the user picks there, since the file carries no
  // slicer project. `lead` goes right before the button, such as the part's
  // lifecycle status, so the two stay side by side when the row wraps; the
  // lines under the row keep the row's whole width.
  import { getContext, tick, type Snippet } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { CoreState } from '../lib/core-state.svelte';
  import type { SlicerSettings } from '../lib/core';
  import { locale, t } from '../lib/i18n/index.svelte';
  import { EXPORT_KINDS } from '../lib/project-actions';
  import { madeForLine } from '../lib/target';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import Icon from './Icon.svelte';

  let { part, lead }: { part: string; lead?: Snippet } = $props();

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');

  let open = $state(false);
  /** Where the menu sits in the window: it floats above the panel, so the
   *  panel's edge does not cut it off. */
  let place = $state({ left: 0, top: 0 });
  let picker = $state<HTMLElement>();
  let menu = $state<HTMLElement>();

  const menuId = $derived(`export.menu.${part}`);
  const running = $derived(core.exporting === part);
  const exported = $derived(core.exported?.part === part ? core.exported.result : null);
  const file = $derived(exported?.ok && typeof exported.measure.file === 'string' ? exported.measure.file : null);
  const size = $derived(typeof exported?.measure.bytes === 'number' ? exported.measure.bytes : 0);
  // What the file is made for, such as "Bambu Lab P1S · 0.4 mm nozzle ·
  // PLA · …". The line goes with any change of the model, a new target
  // included, so the part's own "made for" words it in the user's language
  // (NF-19); the core's line stands in if the two name different targets.
  // Names from the project's files show as text (F-810).
  const madeFor = $derived.by(() => {
    if (!file || typeof exported?.measure.made_for !== 'string') return null;
    const made = core.parts.find((p) => p.id === part)?.made_for;
    return made?.target && made.name === exported.measure.target ? madeForLine(made, t) : exported.measure.made_for;
  });
  const settings = $derived(file ? ((exported?.measure.settings as SlicerSettings | undefined) ?? null) : null);
  // F-802: the core wrote the file, but the part does not fit the plate as
  // modeled. The window words it; the core's reason, in English, is the
  // tooltip (NF-19).
  const misfit = $derived(file ? (exported?.warnings.find((w) => w.code === 'DOES_NOT_FIT') ?? null) : null);

  /** The suggested settings in the user's language. */
  function settingsLine(s: SlicerSettings): string {
    const number = new Intl.NumberFormat(locale(), { maximumFractionDigits: 2 });
    return t('export.settings', {
      layer: number.format(s.layer_height_mm),
      line: number.format(s.line_width_mm),
      walls: s.wall_count,
      top: s.top_layer_count,
      bottom: s.bottom_layer_count,
      infill: number.format(s.sparse_infill_pct),
    });
  }

  function items(): HTMLElement[] {
    return [...(menu?.querySelectorAll<HTMLElement>('[role="menuitem"]:not([disabled])') ?? [])];
  }

  /** The gap between the window's edge and the menu. */
  const EDGE = 4;

  /** Puts the menu right under its button, or above it for want of room. */
  function placeMenu(): void {
    const at = picker?.querySelector('button')?.getBoundingClientRect();
    if (!at) return;
    const width = menu?.offsetWidth ?? 0;
    const height = menu?.offsetHeight ?? 0;
    const below = at.bottom + EDGE;
    place = {
      left: Math.max(EDGE, Math.min(at.left, window.innerWidth - EDGE - width)),
      top: below + height > window.innerHeight - EDGE ? Math.max(EDGE, at.top - EDGE - height) : below,
    };
  }

  async function toggle(): Promise<void> {
    if (open) {
      close();
      return;
    }
    open = true;
    await tick();
    placeMenu();
    items()[0]?.focus();
  }

  function close(): void {
    if (!open) return;
    open = false;
    picker?.querySelector('button')?.focus({ preventScroll: true });
  }

  /** Runs the picked format's action, which the window registers for every part. */
  function pick(format: string): void {
    close();
    actions.run(`export.${format}.${part}`);
  }

  $effect.pre(() =>
    actions.register({
      id: menuId,
      label: () => 'export.menu',
      params: () => ({ part }),
      // From the palette, after it has closed and given its focus back.
      run: () => void tick().then(toggle),
    }),
  );

  function onkeydown(event: KeyboardEvent): void {
    const list = items();
    const at = list.indexOf(document.activeElement as HTMLElement);
    const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: list.length - 1 }[event.key];
    if (to === undefined || list.length === 0) return;
    event.preventDefault();
    list[(to + list.length) % list.length]?.focus();
  }

  // A click or a focus outside closes the menu.
  function onoutside(event: Event): void {
    if (open && !picker?.contains(event.target as Node | null)) open = false;
  }

  // So does scrolling what holds the button, which would leave the menu
  // behind it. Anything else may scroll, such as the chat under a reply.
  function onscroll(event: Event): void {
    if (picker && (event.target as Node).contains(picker)) close();
  }

  function ondocumentkey(event: KeyboardEvent): void {
    if (!open || event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    close();
  }
</script>

<svelte:document
  onpointerdown={onoutside}
  onfocusin={onoutside}
  onscrollcapture={onscroll}
  onkeydowncapture={ondocumentkey}
/>
<svelte:window onresize={() => open && placeMenu()} />

<span class="end">
  {@render lead?.()}
  <span class="picker" bind:this={picker}>
    <ActionButton id={menuId} popup={open}><Icon name="export" size={14} /></ActionButton>
    {#if open}
      <div
        bind:this={menu}
        class="menu"
        role="menu"
        tabindex="-1"
        aria-label={t('export.menu', { part })}
        style:left={`${place.left}px`}
        style:top={`${place.top}px`}
        {onkeydown}
      >
        {#each EXPORT_KINDS as kind (kind.id)}
          <button
            type="button"
            role="menuitem"
            class="item"
            tabindex="-1"
            data-action={`export.${kind.id}.${part}`}
            onclick={() => pick(kind.id)}
          >
            <span>{t(kind.name)}</span><span class="use">{t(kind.use)}</span>
          </button>
        {/each}
      </div>
    {/if}
  </span>
</span>
{#if running}
  <p class="said" role="status">{t('export.running')}</p>
{:else if file}
  <p class="said" role="status" title={core.project ? `${core.project.folder}/${file}` : undefined}>
    {t('export.saved', { file, size: String(Math.max(1, Math.round(size / 1000))) })}
  </p>
  {#if madeFor}
    <p class="said">{t('export.madeFor', { target: madeFor })}</p>
  {/if}
  {#if settings}
    <p class="said">{settingsLine(settings)}</p>
  {/if}
  {#if misfit}
    <p class="said misfit" title={misfit.message ?? undefined}>{t('export.doesNotFit')}</p>
  {/if}
{:else if exported}
  <div class="said"><EditResultLine result={exported} /></div>
{/if}

<style>
  /* The lead and the button, side by side at the end of the row. */
  .end {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-left: auto;
  }
  .picker {
    flex: none;
  }
  .picker :global(.ib) {
    width: 24px;
    height: 24px;
  }
  /* A small menu, as the model menu is. */
  .menu {
    position: fixed;
    z-index: 20;
    width: max-content;
    min-width: 200px;
    padding: 4px;
    border: 1px solid var(--card-line);
    border-radius: 10px;
    background: var(--card);
    box-shadow:
      var(--elev-2),
      0 10px 30px var(--shadow);
    display: flex;
    flex-direction: column;
  }
  .menu:focus {
    outline: none;
  }
  .item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    min-height: 30px;
    padding: 4px 10px;
    border: none;
    border-radius: 6px;
    background: none;
    color: var(--text);
    font: inherit;
    font-size: 13px;
    text-align: left;
    cursor: pointer;
  }
  /* --hover is too close to the card in the dark theme. */
  .item:hover,
  .item:focus-visible {
    background: var(--accent-soft);
    outline: none;
  }
  .use {
    font-size: 12px;
    color: var(--muted);
  }
  .misfit {
    color: var(--warn);
  }
  .said {
    flex-basis: 100%;
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
</style>
