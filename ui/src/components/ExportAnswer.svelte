<script lang="ts">
  // How the last export of a part, a build plate (F-511), a test piece (F-513) or the whole
  // assembly (F-703) went (F-702, F-509), below its row in the project tree or in Print prep's list: the file's name, or why there
  // is none. For the slicer, it also says what the user picks there and
  // whether to turn supports on, since the file carries no slicer project. Where no slicer opened the file, it
  // offers to pick the slicer's program and to show the file in its folder.
  // The lines take the whole width of a row that wraps.
  import { getContext } from 'svelte';
  import { leftOut } from '../lib/assembly';
  import type { BuildPlateView, ExportedOutline, SlicerSettings } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { locale, t } from '../lib/i18n/index.svelte';
  import { piecesTooNear, plateKey, plateSupportNote, slicerMoveNote, type SupportNote, wayOnPlate } from '../lib/plates';
  import { supportSettings, supportTitle } from '../lib/slicing';
  import { madeForLine, targetLine } from '../lib/target';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';

  let {
    part = null,
    plate = null,
    madeAs = part,
    supportsAs = null,
  }: {
    part?: string | null;
    plate?: BuildPlateView | null;
    /** The part whose printer and material it is made for. */
    madeAs?: string | null;
    /** What to do about supports, where the file has several blocks and not each needs them. */
    supportsAs?: SupportNote | null;
  } = $props();

  const core = getContext<CoreState>('core');

  /** Names what was exported, for the core's answer and for the buttons below it. */
  const key = $derived(plate ? plateKey(plate.number) : (part ?? ''));
  const running = $derived(core.exporting === key);
  const exported = $derived(core.exported?.part === key ? core.exported.result : null);
  const file = $derived(core.exportedFile(key));

  // A menu, the palette or a right-click in the view can ask for an export
  // whose row is scrolled away. So its answer comes into view, the first line
  // before the others where not all fit. A frame later, since the list of
  // parts scrolls to it as well and would move it away again.
  let answer = $state<HTMLElement>();
  let asked = false;
  $effect(() => {
    if (running) asked = true;
    else if (asked && exported) {
      asked = false;
      requestAnimationFrame(() => {
        answer?.lastElementChild?.scrollIntoView({ block: 'nearest' });
        answer?.firstElementChild?.scrollIntoView({ block: 'nearest' });
      });
    }
  });

  // F-509: the slicer that opened the file, by the name the core found, or
  // that none did; the core's reason, in English, is then the tooltip.
  const openedIn = $derived(file && typeof exported?.measure.slicer === 'string' ? exported.measure.slicer : null);
  const notOpened = $derived(file ? (exported?.warnings.find((w) => w.code === 'SLICER_NOT_OPENED') ?? null) : null);
  const size = $derived(typeof exported?.measure.bytes === 'number' ? exported.measure.bytes : 0);
  // What the file is made for, such as "Bambu Lab P1S · 0.4 mm nozzle ·
  // PLA · …". The line goes with any change of the model, a new target
  // included, so the part's own "made for" words it in the user's language
  // (NF-19); the core's line stands in if the two name different targets.
  // Names from the project's files show as text (F-810).
  const madeFor = $derived.by(() => {
    if (!file || typeof exported?.measure.made_for !== 'string') return null;
    if (plate) return targetLine(plate.target, t);
    const made = core.parts.find((p) => p.id === madeAs)?.made_for;
    return made?.target && made.name === exported.measure.target ? madeForLine(made, t) : exported.measure.made_for;
  });
  const settings = $derived(file ? ((exported?.measure.settings as SlicerSettings | undefined) ?? null) : null);
  // F-900: the user accepted a warning that support answers, such as an
  // overhang. The file carries no slicer settings, so they turn it on there.
  // On a plate, only for the pieces that need it.
  const supports = $derived.by(() => {
    if (file === null || exported?.measure.supports !== true) return null;
    return (plate ? plateSupportNote(plate) : supportsAs) ?? { text: t('checks.supports'), how: null };
  });
  // F-802: the core wrote the file, but the part does not fit the plate as
  // modeled. The window words it; the core's reason, in English, is the
  // tooltip (NF-19).
  const misfit = $derived(file ? (exported?.warnings.find((w) => w.code === 'DOES_NOT_FIT') ?? null) : null);

  // F-509: the slicer moves what it opens to the middle of the plate, and
  // the printer cannot print all of it there. The way back is as long.
  const moved = $derived.by(() => {
    if (!file || !exported?.warnings.some((w) => w.code === 'MOVED_INTO_THE_WAY')) return null;
    if (plate) return slicerMoveNote(plate, core)?.text ?? null;
    const by = exported.measure.slicer_move_mm as [number, number] | undefined;
    return by ? t('export.slicerMoves', { way: wayOnPlate([-by[0], -by[1]]) }) : null;
  });

  // F-511: the slicer may move two pieces of a plate apart, or warn.
  const near = $derived(file && exported ? piecesTooNear(exported.warnings) : null);

  // F-703: what the outline of a face measures, so that a wrong face or unit
  // shows before anything is cut, and whether the part is more than a sheet
  // cut along it.
  const outline = $derived(file ? ((exported?.measure.outline as ExportedOutline | undefined) ?? null) : null);
  const notAPlate = $derived(file ? (exported?.warnings.find((w) => w.code === 'NOT_A_PLATE') ?? null) : null);
  // The parts that stand nowhere are not in the file of the assembly.
  const missing = $derived(file ? (exported?.warnings.find((w) => w.code === 'NOT_PLACED') ?? null) : null);

  /** What an outline measures, in the user's language. */
  function outlineLine({ size_mm: [width, height], holes, thickness_mm }: ExportedOutline): string {
    const number = new Intl.NumberFormat(locale(), { maximumFractionDigits: 2 });
    const said = { width: number.format(width), height: number.format(height), holes };
    return thickness_mm === undefined ? t('export.outline', said) : t('export.outlineThick', { ...said, thickness: number.format(thickness_mm) });
  }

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
</script>

<div class="answer" bind:this={answer}>
  {#if running}
    <p class="said" role="status">{t('export.running')}</p>
  {:else if file}
    <p class="said" role="status" title={core.project ? `${core.project.folder}/${file}` : undefined}>
      {#if openedIn}
        {t('slicer.opened', { file, slicer: openedIn })}
      {:else}
        {t('export.saved', { file, size: String(Math.max(1, Math.round(size / 1000))) })}
      {/if}
    </p>
    {#if notOpened}
      <p class="said warns" role="status" title={notOpened.message ?? undefined}>
        {core.slicer.in_use === null ? t('slicer.none') : t('slicer.notOpened')}
      </p>
    {/if}
    <div class="acts">
      {#if notOpened}<ActionButton id={`slicer.pick.${key}`} variant="text" tone="primary" />{/if}
      <ActionButton id={`export.show.${key}`} variant="text" tone={notOpened ? 'secondary' : undefined} />
    </div>
    {#if outline}
      <p class="said">{outlineLine(outline)}</p>
    {/if}
    {#if notAPlate}
      <p class="said warns" title={notAPlate.message ?? undefined}>{t('export.notAPlate')}</p>
    {/if}
    {#if missing}
      <p class="said warns" title={missing.message ?? undefined}>{t('export.notPlaced', { parts: leftOut(core).join(', ') })}</p>
    {/if}
    {#if madeFor}
      <p class="said">{t('export.madeFor', { target: madeFor })}</p>
    {/if}
    {#if settings}
      <p class="said">{settingsLine(settings)}</p>
    {/if}
    {#if supports}
      <p class="said needs" title={supportTitle(supports.how)}>{supports.text} {supportSettings(core.slicer)}</p>
    {/if}
    {#if misfit}
      <p class="said warns" title={misfit.message ?? undefined}>{t('export.doesNotFit')}</p>
    {/if}
    {#if moved}
      <p class="said warns" data-slicer-moves>{moved}</p>
    {/if}
    {#if near}
      <p class="said warns" title={near.message ?? undefined}>{t('plates.tooNear')}</p>
    {/if}
  {:else if exported}
    <div class="said"><EditResultLine result={exported} /></div>
  {/if}
</div>

<style>
  /* Only holds the lines together: each is laid out by the row it stands in. */
  .answer {
    display: contents;
  }
  .said.warns {
    color: var(--warn);
  }
  /* What the user must not miss in the slicer. */
  .said.needs {
    color: var(--text);
    font-weight: 500;
  }
  /* What to do with the file, under the line that names it. */
  .acts {
    flex-basis: 100%;
    margin: 2px 0;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .acts :global(.tb) {
    min-height: 24px;
    padding: 1px 8px;
    font-size: 12px;
  }
  .acts :global(.tb:not(.btn)) {
    min-height: 0;
    padding: 1px 3px;
    margin: 0 -3px;
    color: var(--accent);
  }
  .said {
    flex-basis: 100%;
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
</style>
