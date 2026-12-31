<script lang="ts">
  // Settings > Printers and calibration, the fit tables (F-501). It shows
  // the fit table of a printer and material: the default, with where its
  // values come from, until the user calibrates that pair. An imported
  // printer shows the defaults of the built-in one it falls back to
  // (F-500). The wizard saves the fit-test coupon as a 3MF, shows how each
  // of its pieces is tried and what each fit feels like, takes the user's
  // report of how the printed peg and a steel pin fit each hole, and shows
  // the table the core's rules engine gives for it (AD-04). The window
  // computes no fit: it shows the core's numbers and sends the report back.
  // The report is the user's input, like a typed field, until it is saved.
  // The printed peg and the steel pin are reported apart: a column nobody
  // tried stays empty, the table says what is not measured, and the form
  // opens again for the missing one alone (ACW-230).
  import { getContext, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { filled, reportOf, settled, standIns, untried, VALUES, withImplied, type Answers, type Piece } from '../lib/calibration';
  import type { Failure, FitTableView, SavedCoupon, StepFit } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { couponNumbers, couponPicture, type Tried } from '../lib/coupon-pictures';
  import { failureMessage, locale, t, type MessageKey } from '../lib/i18n/index.svelte';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import SolidPicture from './SolidPicture.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');

  const FITS: StepFit[] = ['no_fit', 'press', 'sliding', 'loose'];
  const ROWS: { key: Piece; label: MessageKey }[] = [
    { key: 'peg', label: 'calibration.peg' },
    { key: 'steel', label: 'calibration.steel' },
  ];
  /** What the user tries, as the pictures show it: the key goes into the slots, which the report leaves out. */
  const TRIED: { tried: Tried; name: MessageKey; about: MessageKey }[] = [
    { tried: 'peg', name: 'calibration.peg', about: 'calibration.pegAbout' },
    { tried: 'steel', name: 'calibration.steel', about: 'calibration.steelAbout' },
    { tried: 'key', name: 'calibration.key', about: 'calibration.keyAbout' },
  ];

  let pickedPrinter = $state<string | null>(null);
  let pickedMaterial = $state<string | null>(null);
  // The printer new projects start with shows first. A picked printer may
  // be removed while the section is open.
  const printer = $derived(
    [pickedPrinter, core.printers.default].find((id) => core.fits.printers.some((p) => p.id === id)) ??
      core.fits.printers[0]?.id ??
      '',
  );
  const material = $derived(pickedMaterial ?? core.fits.materials[0]?.id ?? '');
  const printerName = $derived(core.fits.printers.find((p) => p.id === printer)?.name ?? printer);
  const materialName = $derived(core.fits.materials.find((m) => m.id === material)?.name ?? material);
  const table = $derived(core.fits.tables.find((x) => x.printer === printer && x.material === material) ?? null);
  const steps = $derived(core.fits.coupon.steps_mm);
  const peg = $derived(String(core.fits.coupon.peg_mm));
  /** The columns the pictures show, and the step the text explains the numbers by. */
  const shownSteps = $derived(steps.slice(2, 5));
  const example = $derived(shownSteps[1] ?? steps.at(-1) ?? 0);

  /** The wizard, while it is open: the report so far, and what came of it. */
  let wizard = $state(false);
  /** The printer the wizard calibrates. */
  let wizardPrinter = '';
  /** The one piece it asks for, when the user tried the other one before. */
  let only = $state<Piece | null>(null);
  let answers = $state<Record<Piece, Answers>>({ peg: [], steel: [] });
  let coupon = $state<{ saving: boolean; saved: SavedCoupon | null; failure: Failure | null }>({
    saving: false,
    saved: null,
    failure: null,
  });
  /** The core's answer for the full report: the table, or why it is refused. */
  let result = $state<FitTableView | Failure | null>(null);
  let saving = $state(false);
  let saveFailure = $state<Failure | null>(null);
  /** The pair whose calibration was saved last, for the note under the table. */
  let savedFor = $state<string | null>(null);

  const rows = $derived(ROWS.filter(({ key }) => only === null || key === only));
  const tried = $derived(TRIED.filter((piece) => only === null || piece.tried === only));
  /** The answers as the report shows them: with those that follow from the user's. */
  const shown = $derived({ peg: withImplied(answers.peg), steel: withImplied(answers.steel) });
  /** The report to send, once every column is full or empty. */
  const report = $derived(reportOf(answers));
  /** The first column with holes that still wait for an answer. */
  const partly = $derived(rows.find(({ key }) => filled(answers[key]) === 'partly') ?? null);
  const resultTable = $derived(result !== null && !('code' in result) ? result : null);
  const refusal = $derived(result !== null && 'code' in result ? result : null);

  /** Counts coupon saves, so a save from a wizard that was closed or started again is dropped. */
  let couponAsk = 0;

  let wizardCard = $state<HTMLElement>();
  function start(piece: Piece | null = null): void {
    couponAsk += 1;
    only = piece;
    answers = { peg: steps.map(() => null), steel: steps.map(() => null) };
    coupon = { saving: false, saved: null, failure: null };
    result = null;
    saveFailure = null;
    savedFor = null;
    wizardPrinter = printer;
    pickedPrinter = printer;
    wizard = true;
    // The steps open below the table, which fills a small window.
    void tick().then(() => wizardCard?.scrollIntoView({ block: 'start' }));
  }

  // The first-run guide opens the wizard for the first part's printer and
  // material, where the user enters how the coupon's holes fit. A note in
  // Checks opens it for the one piece its calibration waits for.
  $effect.pre(() => {
    const asked = view.calibrate;
    if (asked === null) return;
    untrack(() => {
      view.calibrate = null;
      pickedPrinter = asked.printer;
      pickedMaterial = asked.material;
      if (table === null) return;
      start(asked.piece ?? null);
    });
  });

  // A report is about one printer: without it, the wizard closes.
  $effect.pre(() => {
    if (wizard && printer !== wizardPrinter) {
      couponAsk += 1;
      wizard = false;
    }
  });

  async function saveCoupon(): Promise<void> {
    const ask = ++couponAsk;
    coupon = { saving: true, saved: null, failure: null };
    const saved = await core.saveCoupon(t('calibration.dialogTitle'), t('calibration.dialogFilter'));
    if (ask !== couponAsk || !wizard) return;
    coupon = {
      saving: false,
      saved: saved === false ? null : saved,
      failure: saved === false ? core.failure : null,
    };
  }

  // Each full report goes to the core, which answers with the table; the
  // answer to an older report is dropped.
  let asked = 0;
  $effect(() => {
    const full = report;
    if (!wizard || full === null) {
      // An answer still on its way is for a report that no longer holds.
      asked += 1;
      result = null;
      return;
    }
    const ask = ++asked;
    void core.previewCalibration(printer, material, full).then((answer) => {
      if (ask === asked) result = answer;
    });
  });

  async function save(): Promise<void> {
    if (report === null) return;
    saving = true;
    saveFailure = null;
    try {
      if (await core.calibrate(printer, material, report)) {
        wizard = false;
        savedFor = `${printer} ${material}`;
      } else {
        saveFailure = core.failure;
      }
    } finally {
      saving = false;
    }
  }

  $effect.pre(() => {
    const removes = [
      actions.register({
        id: 'calibration.start',
        label: () => 'calibration.start',
        title: () => 'calibration.startTitle',
        params: () => ({ printer: printerName, material: materialName }),
        palette: false,
        enabled: () => !wizard && table !== null,
        run: () => start(),
      }),
      ...ROWS.map(({ key }) =>
        actions.register({
          id: `calibration.add.${key}`,
          label: () => `calibration.add.${key}`,
          title: () => `fits.restTitle.${key}`,
          palette: false,
          enabled: () => !wizard && table !== null,
          run: () => start(key),
        }),
      ),
      actions.register({
        id: 'calibration.saveCoupon',
        label: () => 'calibration.saveCoupon',
        title: () => 'calibration.saveCouponTitle',
        palette: false,
        enabled: () => wizard && !coupon.saving,
        run: () => void saveCoupon(),
      }),
      actions.register({
        id: 'calibration.save',
        label: () => 'calibration.save',
        title: () => 'calibration.saveTitle',
        params: () => ({ printer: printerName, material: materialName }),
        palette: false,
        enabled: () => wizard && resultTable !== null && !saving,
        run: () => void save(),
      }),
      actions.register({
        id: 'calibration.cancel',
        label: () => 'calibration.cancel',
        palette: false,
        enabled: () => wizard && !saving,
        run: () => {
          couponAsk += 1;
          wizard = false;
        },
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  /** A length in mm per side, in the UI language: 0.10, 0.25, 0.186 (0,10 in German). */
  function mm(value: number, digits = 3): string {
    return new Intl.NumberFormat(locale(), { minimumFractionDigits: 2, maximumFractionDigits: digits }).format(value);
  }

  /** A hole's label as the coupon prints it: its clearance in hundredths of a mm. */
  function label(step: number): string {
    return String(Math.round(step * 100)).padStart(2, '0');
  }

  /** Takes the user's answer for hole `i`. The list goes back to what follows from the others when it is emptied. */
  function answer(piece: Piece, i: number, list: HTMLSelectElement): void {
    answers[piece][i] = list.value === '' ? null : (list.value as StepFit);
    list.value = shown[piece][i] ?? '';
  }

  /** What stands in for the values that were not measured, in words: one note for each reason. */
  function notes(shownTable: FitTableView): MessageKey[] {
    return standIns(shownTable).flatMap((standIn): MessageKey[] => {
      if (standIn === 'between_holes') return ['calibration.note.between'];
      if (standIn === 'peg_room') return ['calibration.note.pegRoom'];
      return untried(shownTable).map((piece): MessageKey => `calibration.note.default.${piece}`);
    });
  }

  function kB(bytes: number): string {
    return String(Math.max(1, Math.round(bytes / 1000)));
  }
</script>

{#snippet value({ value, key }: (typeof VALUES)[number], shownTable: FitTableView)}
  {@const standIn = shownTable.not_measured[value]}
  <th scope="row">{t(`calibration.value.${value}`)}<span class="under">{t(`calibration.means.${value}`)}</span></th>
  <td class="num">
    {t('calibration.perSide', { value: mm(shownTable[key]) })}
    {#if shownTable.calibrated}
      <span class={settled(standIn) ? 'under' : 'under open'} data-basis={standIn ?? 'measured'}>
        {t(`calibration.basis.${standIn ?? 'measured'}`)}
      </span>
    {/if}
  </td>
{/snippet}

{#snippet explained(shownTable: FitTableView)}
  {#each notes(shownTable) as note (note)}
    <p class="note">{t(note)}</p>
  {/each}
{/snippet}

{#snippet sources(shownTable: FitTableView)}
  <h5>{t('calibration.sources')}</h5>
  <ul class="sources">
    {#each shownTable.sources as source (source.url)}
      <li>{source.title}: <span class="url">{source.url}</span></li>
    {/each}
  </ul>
{/snippet}

{#if core.fits.error}
  <p class="bad" role="alert">{failureMessage(core.fits.error.code)} {core.fits.error.detail}</p>
{:else if core.fits.printers.length === 0}
  <p class="empty">{t('settings.printers.empty')}</p>
{:else}
  <h4>{t('calibration.title')}</h4>
  {#if core.fits.library_error}
    <p class="bad" role="alert">{failureMessage(core.fits.library_error.code)} {core.fits.library_error.detail}</p>
  {/if}
  <div class="pick">
    <div class="field">
      <label for="calibration-printer">{t('calibration.printer')}</label>
      <select
        id="calibration-printer"
        value={printer}
        disabled={wizard}
        onchange={(e) => {
          pickedPrinter = e.currentTarget.value;
          savedFor = null;
        }}
      >
        {#each core.fits.printers as p (p.id)}
          <option value={p.id}>{p.name}</option>
        {/each}
      </select>
    </div>
    <div class="field">
      <label for="calibration-material">{t('calibration.material')}</label>
      <select
        id="calibration-material"
        value={material}
        disabled={wizard}
        onchange={(e) => {
          pickedMaterial = e.currentTarget.value;
          savedFor = null;
        }}
      >
        {#each core.fits.materials as m (m.id)}
          <option value={m.id}>{m.name}</option>
        {/each}
      </select>
    </div>
  </div>

  {#if table}
    <section class="card" aria-labelledby="fit-table-title">
      <div class="card-head">
        <h4 id="fit-table-title">{t('calibration.table')}</h4>
        <span class={table.calibrated ? 'badge' : 'badge plain'}>
          {t(table.calibrated ? 'calibration.calibrated' : table.corrected ? 'calibration.corrected' : 'calibration.default')}
        </span>
      </div>
      <table class="values">
        <tbody>
          {#each VALUES as v (v.key)}
            <tr>{@render value(v, table)}</tr>
          {/each}
        </tbody>
      </table>
      {#if table.unreadable}
        <p class="bad">{t('calibration.unreadable', { detail: table.unreadable })}</p>
      {/if}
      {#if !table.calibrated}
        {#if table.default_of}
          <p class="note">{t('calibration.defaultOf', { printer: table.default_of, material: materialName })}</p>
        {/if}
        <p class="note">{t(table.corrected ? 'calibration.correctedNote' : 'calibration.defaultNote')}</p>
        {@render sources(table)}
      {:else}
        {@render explained(table)}
        {#if table.sources.length > 0}{@render sources(table)}{/if}
      {/if}
      {#if savedFor === `${printer} ${material}` && table.calibrated}
        <p class="note" role="status">{t('calibration.savedTable', { printer: printerName, material: materialName })}</p>
      {/if}
      {#if !wizard}
        <div class="actions">
          {#each untried(table) as piece (piece)}
            <ActionButton id="calibration.add.{piece}" variant="text" tone="primary" />
          {/each}
          <ActionButton id="calibration.start" variant="text" tone="secondary" />
        </div>
      {/if}
    </section>
  {/if}

  {#if wizard}
    <section class="card wizard" bind:this={wizardCard} aria-label={t('calibration.wizard')}>
      {#if only === null}
        <h4>{t('calibration.step1')}</h4>
        <p class="note">{t('calibration.step1About', { printer: printerName, material: materialName })}</p>
        <div class="actions">
          <ActionButton id="calibration.saveCoupon" variant="text" tone="secondary" />
          {#if coupon.saving}
            <span class="note" role="status">{t('calibration.building')}</span>
          {:else if coupon.saved}
            <span class="note" role="status">{t('calibration.couponSaved', { size: kB(coupon.saved.bytes) })}</span>
          {:else if coupon.failure}
            <span class="bad" role="alert">{failureMessage(coupon.failure.code)} {coupon.failure.detail}</span>
          {:else}
            <span class="note">{t('calibration.printed')}</span>
          {/if}
        </div>
      {/if}

      <h4>{t(only === null ? 'calibration.step2' : `calibration.only.${only}`)}</h4>
      <p class="note">
        {t('calibration.step2About', {
          first: label(steps[0] ?? 0),
          last: label(steps.at(-1) ?? 0),
          number: label(example),
          step: mm(example, 2),
        })}
      </p>
      <ul class={only === null ? 'tries' : 'tries alone'}>
        {#each tried as { tried: piece, name, about } (piece)}
          <li>
            <div class="picture">
              <SolidPicture picture={couponPicture(piece)} texts={couponNumbers(shownSteps.map(label))} />
            </div>
            <div class="how">
              <strong>{t(name, { peg })}</strong>
              <span class="note">{t(about)}</span>
              {#if piece === 'steel' && only === null}<span class="note">{t('calibration.steelLater')}</span>{/if}
            </div>
          </li>
        {/each}
      </ul>
      <p class="note">{t('calibration.feel')}</p>
      <dl class="feels">
        {#each FITS as fit (fit)}
          <dt>{t(`calibration.fit.${fit}`)}</dt>
          <dd>{t(`calibration.feel.${fit}`)}</dd>
        {/each}
      </dl>
      <p class="note">{t('calibration.between')}</p>
      <table class="report">
        <thead>
          <tr>
            <th scope="col">{t('calibration.hole')}</th>
            <th scope="col">{t('calibration.clearance')}</th>
            {#each rows as row (row.key)}
              <th scope="col">{t(row.label, { peg })}</th>
            {/each}
          </tr>
        </thead>
        <tbody>
          {#each steps as step, i (i)}
            <tr>
              <th scope="row" class="num">{label(step)}</th>
              <td class="num muted">{t('calibration.room', { value: mm(step, 2) })}</td>
              {#each rows as row (row.key)}
                <td>
                  <select
                    class={{ follows: answers[row.key][i] === null }}
                    aria-label={t('calibration.cell', { thing: t(row.label, { peg }), step: mm(step, 2) })}
                    value={shown[row.key][i] ?? ''}
                    onchange={(e) => answer(row.key, i, e.currentTarget)}
                  >
                    <option value="">{t('calibration.fit.unset')}</option>
                    {#each FITS as fit (fit)}
                      <option value={fit}>{t(`calibration.fit.${fit}`)}</option>
                    {/each}
                  </select>
                </td>
              {/each}
            </tr>
          {/each}
        </tbody>
      </table>

      <p class="note">{t('calibration.follows')}</p>

      <h4>{t(only === null ? 'calibration.step3' : 'calibration.check')}</h4>
      {#if partly}
        <p class="note">{t('calibration.fillRow', { thing: t(partly.label, { peg }) })}</p>
      {:else if report === null}
        <p class="note">{t(only === null ? 'calibration.fillAny' : 'calibration.fillOne')}</p>
      {:else if refusal?.code === 'calibration_invalid'}
        <p class="bad" role="alert">{failureMessage(refusal.code)} {refusal.detail}</p>
      {:else if refusal}
        <p class="bad" role="alert" title={refusal.detail}>{failureMessage(refusal.code)}</p>
      {:else if resultTable && table}
        <table class="values result" aria-label={t('calibration.resultTitle')}>
          <thead>
            <tr>
              <td></td>
              <th scope="col">{t('calibration.new')}</th>
              <th scope="col">{t('calibration.now')}</th>
            </tr>
          </thead>
          <tbody>
            {#each VALUES as v (v.key)}
              <tr>
                {@render value(v, resultTable)}
                <td class="num muted">{t('calibration.perSide', { value: mm(table[v.key]) })}</td>
              </tr>
            {/each}
          </tbody>
        </table>
        {@render explained(resultTable)}
      {/if}
      {#if saveFailure}
        <p class="bad" role="alert">{failureMessage(saveFailure.code)} {saveFailure.detail}</p>
      {/if}
      <div class="actions">
        <ActionButton id="calibration.save" variant="text" tone="primary" />
        <ActionButton id="calibration.cancel" variant="text" tone="secondary" />
      </div>
    </section>
  {/if}
{/if}

<style>
  .pick {
    display: flex;
    flex-wrap: wrap;
    gap: 8px 16px;
    margin: 8px 0 12px;
  }
  .pick .field {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .pick label {
    color: var(--muted);
  }
  .card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 14px;
    margin-bottom: 12px;
  }
  .card-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  h4 {
    margin: 0;
    font-size: 13px;
  }
  h5 {
    margin: 0;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .badge {
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 11px;
    color: var(--accent);
    background: var(--accent-soft);
  }
  .badge.plain {
    color: var(--muted);
    background: var(--sunken);
  }
  .values {
    border-collapse: collapse;
    font-size: 12px;
  }
  .values th,
  .values td {
    text-align: left;
    vertical-align: top;
    padding: 2px 24px 2px 0;
    font-weight: normal;
  }
  .values th[scope='row'] {
    color: var(--text);
  }
  .values .under {
    display: block;
    color: var(--muted);
  }
  .values .open {
    color: var(--warn);
  }
  .tries {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 12px;
    margin: 0;
    padding: 0;
    list-style: none;
    font-size: 12px;
  }
  .tries.alone {
    grid-template-columns: 1fr;
  }
  .tries li,
  .tries .how {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .tries.alone li {
    flex-direction: row;
    align-items: center;
    gap: 16px;
  }
  .tries .picture {
    height: 150px;
  }
  .tries.alone .picture {
    flex: 0 0 160px;
  }
  .feels {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 2px 12px;
    margin: 0;
    font-size: 12px;
  }
  .feels dt {
    font-weight: 600;
  }
  .feels dd {
    margin: 0;
    color: var(--muted);
  }
  .report {
    border-collapse: collapse;
    font-size: 12px;
  }
  .report th,
  .report td {
    padding: 2px 12px 2px 0;
    text-align: left;
    font-weight: normal;
  }
  .report th[scope='row'] {
    color: var(--muted);
    white-space: nowrap;
    padding-right: 8px;
  }
  select {
    box-sizing: border-box;
    font: inherit;
    font-size: 12px;
    color: var(--text);
    padding: 2px 6px;
    background: var(--card);
    border: 1px solid var(--input-border);
    border-radius: 6px;
  }
  .report select {
    width: 170px;
  }
  /* What the app filled in from the user's other answers. */
  .report select.follows {
    color: var(--muted);
  }
  .report thead th {
    color: var(--muted);
  }
  .num {
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .muted {
    color: var(--muted);
  }
  .sources {
    margin: 0;
    padding-left: 18px;
    font-size: 12px;
    color: var(--muted);
  }
  .url {
    overflow-wrap: anywhere;
    user-select: text;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .note {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
  .empty {
    margin: 0;
    color: var(--muted);
  }
  .bad {
    margin: 0;
    color: var(--bad);
  }
</style>
