<script lang="ts">
  // Settings > Printers and calibration, the printers (F-500, F-801): the
  // built-in ones, the ones imported from OrcaSlicer or PrusaSlicer, and
  // which one new projects start with. The import lists the printer presets
  // of the installed slicers. The core reads them from the slicers' files
  // and works out each profile; the window only names the preset to keep.
  // Removing an imported printer asks first, since its calibrated fit
  // tables go with it. Names from a slicer show as text.
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { Failure, PresetRefusal, PresetView, PrinterProfile, PrinterView, Slicer, SlicerView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { failureMessage, locale, t } from '../lib/i18n/index.svelte';
  import { nozzleLabel } from '../lib/target';
  import ActionButton from './ActionButton.svelte';

  /**
   * The first part of this section's action ids: the first-run guide shows
   * the section too, and may be open behind the settings.
   */
  let { scope = 'printers' }: { scope?: string } = $props();
  const uid = $props.id();

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');

  const SLICERS: Record<Slicer, string> = { orcaslicer: 'OrcaSlicer', prusaslicer: 'PrusaSlicer' };

  /** Whether the import is open, and what the last look for slicers found. */
  let importing = $state(false);
  let looking = $state(false);
  let slicers = $state<SlicerView[]>([]);
  let scanFailure = $state<Failure | null>(null);
  let busy = $state(false);
  /**
   * Why the core refused the last command, and the row it was for, where
   * it shows. It goes with the next command or look.
   */
  let refused = $state<{ row: string; failure: Failure } | null>(null);
  /** The printer whose removal waits for the user's OK. */
  let asking = $state<string | null>(null);

  const printerOf = (id: string): PrinterView | undefined => core.printers.printers.find((p) => p.id === id);
  const nameOf = (id: string): string => printerOf(id)?.profile?.name ?? id;
  const presetOf = (slicer: Slicer, preset: string): PresetView | undefined =>
    slicers.find((s) => s.slicer === slicer)?.presets.find((p) => p.preset === preset);

  /** The printer a preset was imported as, if it was. */
  function importedAs(slicer: Slicer, preset: string): PrinterView | undefined {
    return core.printers.printers.find(
      ({ profile }) => profile?.imported?.slicer === slicer && profile.imported.preset === preset,
    );
  }

  /** What an import of the preset would do now. */
  function stateOf(slicer: Slicer, found: PresetView): 'new' | 'changed' | 'same' {
    const kept = importedAs(slicer, found.preset)?.profile;
    if (!kept || !found.profile) return 'new';
    // The id is the library's; the slicer's side only suggests one.
    return JSON.stringify({ ...kept, id: '' }) === JSON.stringify({ ...found.profile, id: '' }) ? 'same' : 'changed';
  }

  const num = (value: number) => new Intl.NumberFormat(locale(), { maximumFractionDigits: 2 }).format(value);

  /** Such as "220 × 220 × 250 mm · 0.4 mm brass nozzle · layers 0.08 to 0.32 mm". */
  function facts(profile: PrinterProfile): string {
    const { x_mm, y_mm, z_mm } = profile.build_volume;
    const size = t('printers.size', { x: num(x_mm), y: num(y_mm), z: num(z_mm) });
    const sizes = [...new Set(profile.nozzles.map((n) => n.diameter_mm))].sort((a, b) => a - b);
    const nozzle = profile.nozzles.find((n) => n.included) ?? profile.nozzles[0];
    if (!nozzle) return size;
    const nozzles =
      sizes.length === 1
        ? nozzleLabel(nozzle.diameter_mm, nozzle.material, t)
        : t('printers.nozzles', { sizes: new Intl.ListFormat(locale(), { type: 'unit' }).format(sizes.map(num)) });
    const layers = t(sizes.length === 1 ? 'printers.layers' : 'printers.layersWith', {
      min: num(nozzle.min_layer_mm),
      max: num(nozzle.max_layer_mm),
      mm: num(nozzle.diameter_mm),
    });
    return [size, nozzles, layers].join(' · ');
  }

  function why(refusal: PresetRefusal): string {
    switch (refusal.kind) {
      case 'resin':
        return t('printers.refusal.resin');
      case 'bed_shape':
        return t('printers.refusal.bedShape');
      case 'missing_parent':
        return t('printers.refusal.missingParent', { parent: refusal.parent });
      case 'unreadable':
        return t('printers.refusal.unreadable', { detail: refusal.detail });
    }
  }

  /** Counts the looks, so the answer to an older one is dropped. */
  let asked = 0;
  async function look(): Promise<void> {
    const ask = ++asked;
    refused = null;
    importing = true;
    looking = true;
    const found = await core.scanSlicers();
    if (ask !== asked) return;
    looking = false;
    slicers = Array.isArray(found) ? found : [];
    scanFailure = Array.isArray(found) ? null : found;
  }

  function close(): void {
    asked += 1;
    refused = null;
    importing = false;
    looking = false;
    slicers = [];
    scanFailure = null;
  }

  /** The row of a printer, and of a preset in the import. */
  const printerRow = (id: string) => `printer ${id}`;
  const presetRow = (slicer: Slicer, preset: string) => `${slicer} ${preset}`;

  /** Runs a command for a row, and keeps why it was refused. */
  async function run(row: string, command: () => Promise<unknown>): Promise<void> {
    busy = true;
    refused = null;
    try {
      const done = await command();
      if (!done && core.failure) refused = { row, failure: core.failure };
    } finally {
      busy = false;
    }
  }

  // Every button is a registered action (NF-20). They need what the section
  // shows, so they live here, as the other settings' do.
  $effect.pre(() => {
    const removes = [
      actions.register({
        id: `${scope}.look`,
        label: () => (importing ? 'printers.lookAgain' : 'printers.import'),
        title: () => (importing ? 'printers.lookAgainTitle' : 'printers.importTitle'),
        palette: false,
        enabled: () => !looking,
        run: () => void look(),
      }),
      actions.register({
        id: `${scope}.close`,
        label: () => 'printers.close',
        title: () => 'printers.closeTitle',
        palette: false,
        enabled: () => importing,
        run: close,
      }),
      actions.register({
        id: `${scope}.confirm`,
        label: () => 'printers.remove',
        title: () => 'printers.removeTitle',
        params: () => ({ name: nameOf(asking ?? '') }),
        palette: false,
        enabled: () => core.printers.editable && !busy && asking !== null,
        run: () => {
          const id = asking;
          if (id === null) return;
          void run(printerRow(id), () => core.removePrinter(id)).then(() => (asking = null));
        },
      }),
      actions.register({
        id: `${scope}.cancel`,
        label: () => 'printers.cancel',
        palette: false,
        // A removal under way cannot be taken back.
        enabled: () => asking !== null && !busy,
        run: () => (asking = null),
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  // Each printer's own actions. They look the printer up as the slice has
  // it now: a button keeps the action it got first.
  $effect.pre(() => {
    const removes = core.printers.printers.flatMap(({ id, origin }) => [
      actions.register({
        id: `${scope}.default.${id}`,
        label: () => 'printers.useDefault',
        title: () => 'printers.useDefaultTitle',
        params: () => ({ name: nameOf(id) }),
        palette: false,
        enabled: () => !busy && core.printers.default !== id && printerOf(id)?.profile != null,
        run: () => void run(printerRow(id), () => core.setDefaultPrinter(id)),
      }),
      ...(origin === 'imported'
        ? [
            actions.register({
              id: `${scope}.remove.${id}`,
              label: () => 'printers.removeAsk',
              title: () => 'printers.removeTitle',
              params: () => ({ name: nameOf(id) }),
              palette: false,
              enabled: () => core.printers.editable && !busy && asking === null,
              run: () => (asking = id),
            }),
          ]
        : []),
    ]);
    return () => removes.forEach((remove) => remove());
  });

  // One action per preset, to import it or take its new values.
  $effect.pre(() => {
    const removes = slicers.flatMap(({ slicer, presets }) =>
      presets
        .filter((p) => p.profile)
        .map(({ preset }) => {
          const now = () => {
            const found = presetOf(slicer, preset);
            return found ? stateOf(slicer, found) : 'new';
          };
          return actions.register({
            id: `${scope}.import.${slicer}.${preset}`,
            label: () => (now() === 'changed' ? 'printers.update' : 'printers.importOne'),
            title: () => (now() === 'changed' ? 'printers.updateTitle' : 'printers.importOneTitle'),
            params: () => ({ name: preset, slicer: SLICERS[slicer] }),
            palette: false,
            enabled: () => core.printers.editable && !busy && now() !== 'same',
            run: () => void run(presetRow(slicer, preset), () => core.importPrinter(slicer, preset)),
          });
        }),
    );
    return () => removes.forEach((remove) => remove());
  });
</script>

{#snippet refusal(row: string)}
  {#if refused?.row === row}
    <p class="bad refused" role="alert">{failureMessage(refused.failure.code)} {refused.failure.detail}</p>
  {/if}
{/snippet}

{#snippet presets(slicer: Slicer, list: PresetView[])}
  <ul class="rows">
    {#each list as found (found.preset)}
      <li>
        <div class="what">
          <span class="name">{found.preset}</span>
          <span class="facts" class:no={found.refusal}>
            {found.profile ? facts(found.profile) : found.refusal ? why(found.refusal) : ''}
          </span>
        </div>
        {#if found.profile}
          {#if stateOf(slicer, found) === 'same'}
            <span class="badge">{t('printers.imported')}</span>
          {:else}
            <ActionButton id={`${scope}.import.${slicer}.${found.preset}`} variant="text" tone="secondary" />
          {/if}
        {/if}
        {@render refusal(presetRow(slicer, found.preset))}
      </li>
    {/each}
  </ul>
{/snippet}

<section aria-labelledby={`${uid}-title`}>
  <div class="head">
    <h4 id={`${uid}-title`}>{t('printers.title')}</h4>
    {#if !importing}
      <ActionButton id={`${scope}.look`} variant="text" tone="secondary" />
    {/if}
  </div>
  <p class="note">{t('printers.about')}</p>
  {#if core.printers.error}
    <p class="bad" role="alert">
      {failureMessage(core.printers.error.code)}
      {t('printers.libraryError', { detail: core.printers.error.detail })}
    </p>
  {:else if !core.printers.editable}
    <p class="note">{t('printers.opening')}</p>
  {/if}
  {#if importing}
    <section class="card import" aria-labelledby={`${uid}-import`}>
      <div class="head">
        <h4 id={`${uid}-import`}>{t('printers.importFrom')}</h4>
        <ActionButton id={`${scope}.look`} variant="text" />
        <ActionButton id={`${scope}.close`} variant="text" />
      </div>
      {#if looking}
        <p class="note" role="status">{t('printers.looking')}</p>
      {:else if scanFailure}
        <p class="bad" role="alert">{failureMessage(scanFailure.code)} {scanFailure.detail}</p>
      {:else if slicers.length === 0}
        <p class="note" role="status">{t('printers.none')}</p>
      {:else}
        <p class="note">{t('printers.importAbout')}</p>
        {#each slicers as s (s.slicer)}
          <div role="group" aria-label={s.name}>
            <h5>{s.name}</h5>
            {#if s.presets.length === 0}
              <p class="note">{t('printers.noPresets', { slicer: s.name })}</p>
            {/if}
            {#if s.presets.some((p) => p.own)}
              <p class="group">{t('printers.own')}</p>
              {@render presets(s.slicer, s.presets.filter((p) => p.own))}
            {/if}
            {#if s.presets.some((p) => !p.own)}
              <p class="group">{t('printers.shipped')}</p>
              {@render presets(s.slicer, s.presets.filter((p) => !p.own))}
            {/if}
            {#if s.problems.length > 0}
              <details>
                <summary>{t('printers.problems', { count: s.problems.length })}</summary>
                <ul class="problems">
                  {#each s.problems as problem, i (i)}
                    <li>{problem.file}: {problem.detail}</li>
                  {/each}
                </ul>
              </details>
            {/if}
          </div>
        {/each}
      {/if}
    </section>
  {/if}
  <ul class="rows card" aria-label={t('printers.title')}>
    {#each core.printers.printers as p (p.id)}
      <li>
        <div class="what">
          <span class="name">
            {p.profile?.name ?? p.id}
            <span class="badge plain">
              {p.profile?.imported
                ? t('printers.from', { slicer: SLICERS[p.profile.imported.slicer] })
                : t(p.origin === 'built_in' ? 'printers.builtIn' : 'printers.imported')}
            </span>
            {#if p.id === core.printers.default}<span class="badge">{t('printers.isDefault')}</span>{/if}
          </span>
          {#if p.profile}
            <span class="facts">{facts(p.profile)}</span>
          {:else}
            <span class="bad">{t('printers.unreadable', { detail: p.error ?? '' })}</span>
          {/if}
        </div>
        {#if p.profile && p.id !== core.printers.default}
          <ActionButton id={`${scope}.default.${p.id}`} variant="text" />
        {/if}
        {#if p.origin === 'imported'}
          <ActionButton id={`${scope}.remove.${p.id}`} variant="text" />
        {/if}
        {#if asking === p.id}
          <div class="ask" role="group" aria-labelledby={`${uid}-ask`}>
            <p id={`${uid}-ask`}>{t('printers.ask', { name: nameOf(p.id) })}</p>
            <ActionButton id={`${scope}.confirm`} variant="text" tone="primary" />
            <ActionButton id={`${scope}.cancel`} variant="text" tone="secondary" />
          </div>
        {/if}
        {@render refusal(printerRow(p.id))}
      </li>
    {/each}
  </ul>
</section>

<style>
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .head h4 {
    flex: 1;
  }
  h4 {
    margin: 0;
    font-size: 13px;
  }
  h5 {
    margin: 8px 0 0;
    font-size: 12px;
    font-weight: 600;
  }
  .note {
    margin: 4px 0 8px;
    font-size: 12px;
    color: var(--muted);
  }
  .group {
    margin: 6px 0 2px;
    font-size: 11px;
    color: var(--muted);
  }
  .rows {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .rows.card {
    padding: 2px 12px;
    margin-bottom: 12px;
  }
  .rows li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 8px;
    padding: 7px 0;
  }
  .rows li + li {
    border-top: 1px solid var(--card-line);
  }
  .rows :global(.tb) {
    white-space: nowrap;
  }
  .what {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .name {
    overflow-wrap: anywhere;
  }
  .facts {
    font-size: 12px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
    overflow-wrap: anywhere;
  }
  .facts.no {
    color: var(--warn);
  }
  .badge {
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 11px;
    white-space: nowrap;
    color: var(--accent);
    background: var(--accent-soft);
  }
  .badge.plain {
    color: var(--muted);
    background: var(--sunken);
  }
  .ask {
    flex-basis: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--sunken);
  }
  .ask p {
    flex: 1;
    margin: 0;
    font-size: 12px;
  }
  .import {
    padding: 12px 14px;
    margin-bottom: 12px;
  }
  details {
    margin-top: 6px;
    font-size: 12px;
    color: var(--muted);
  }
  .problems {
    margin: 4px 0 0;
    padding-left: 18px;
    overflow-wrap: anywhere;
    user-select: text;
  }
  .bad {
    margin: 0 0 8px;
    font-size: 12px;
    color: var(--bad);
  }
  .refused {
    flex-basis: 100%;
    margin: 0;
    overflow-wrap: anywhere;
  }
</style>
