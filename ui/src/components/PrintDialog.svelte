<script lang="ts">
  // The print dialog (F-807, F-810; docs/architecture.md, "Printer paths"):
  // the plate as it will print, drawn from the sliced file itself, with the
  // printer, nozzle, plate and filament it is for, what it takes, and what
  // still warns. Start hands that file to Bambu Connect, where the user picks
  // their printer and sends it. The core slices it while the dialog is open,
  // before anything else, and takes no other job than the one shown here.
  // No tool of a model opens the dialog or clicks Start.
  import { getContext, onDestroy, onMount, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { PrintOf } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { PRINT_JOB, bareNote, printName, sameOf, slicerWarning, stillWarns, targetOf, whyHeld, whyNoJob } from '../lib/print-dialog';
  import { filament, money, printTime, slicedBy, sliceTitle, supportText } from '../lib/slicing';
  import { nozzleLabel } from '../lib/target';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import Modal from './Modal.svelte';
  import Notice from './Notice.svelte';
  import Working from './Working.svelte';

  let { of }: { of: PrintOf } = $props();

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');
  const actions = getContext<Actions>('actions');

  const what = $derived(printName(of));
  const target = $derived(targetOf(core, of));
  /** What the core says of this dialog; it may still have the one before. */
  const now = $derived(core.print && sameOf(core.print.of, of) ? core.print : null);
  const job = $derived(now?.job ?? null);
  const warns = $derived((job?.warnings ?? []).map(slicerWarning));
  const accepted = $derived(stillWarns(core, of));
  const bare = $derived(now ? bareNote(core, now) : null);

  /** The core did not take what was asked for last; `core.failure` says why. */
  let failed = $state(false);
  let looking = $state(false);
  /** The picture of the job with that name. */
  let picture = $state.raw<{ job: string; png: string | null } | null>(null);
  const shown = $derived(picture !== null && picture.job === job?.id ? picture : null);

  /** The job Start handed over from here: its answer says nothing of another one. */
  let started = $state<string | null>(null);
  const starting = $derived(core.exporting === PRINT_JOB);
  const answer = $derived(started !== null && started === job?.id && core.exported?.part === PRINT_JOB ? core.exported.result : null);
  const sent = $derived(answer?.ok === true && typeof answer.measure.sent_to === 'string');
  const notSent = $derived(answer?.ok ? (answer.warnings.find((w) => w.code === 'PRINT_NOT_SENT') ?? null) : null);
  const file = $derived(answer ? core.exportedFile(PRINT_JOB) : null);

  /** Has it sliced, with the slicer's settings as they are now. */
  async function slice(): Promise<void> {
    failed = !(await core.printDialog(of));
  }

  onMount(() => void slice());
  // Closed, nothing is left that could be started.
  onDestroy(() => void core.printDialog(null));

  const id = $derived(job?.id);
  $effect(() => {
    const asked = id;
    if (asked === undefined) return;
    void untrack(() => core.printPicture(asked)).then((png) => (picture = { job: asked, png }));
  });

  function close(): void {
    if (view.dialog === 'print') view.closeDialog();
  }

  async function start(): Promise<void> {
    if (!job) return;
    started = job.id;
    await core.startPrint(of, job.id, t('printDialog.label', { what }));
    failed = core.exported?.part !== PRINT_JOB;
  }

  $effect.pre(() => {
    const removes = [
      actions.register({
        id: 'print.start',
        label: () => 'printDialog.start',
        title: () => 'printDialog.startTitle',
        palette: false,
        enabled: () => job !== null && core.slicer.connect && core.exporting === null,
        why: () => (job !== null && !core.slicer.connect ? 'printDialog.whyConnect' : null),
        run: () => void start(),
      }),
      actions.register({ id: 'print.close', label: () => 'printDialog.close', palette: false, run: close }),
      actions.register({ id: 'print.again', label: () => 'printDialog.again', palette: false, enabled: () => core.pending === 0, run: () => void slice() }),
      actions.register({ id: 'print.getConnect', label: () => 'printDialog.getConnect', title: () => 'printDialog.getConnectTitle', palette: false, run: () => void core.showConnectPage() }),
      actions.register({
        id: 'print.look',
        label: () => 'slicer.lookAgain',
        title: () => 'printDialog.lookTitle',
        palette: false,
        enabled: () => !looking,
        run: () => {
          looking = true;
          void core.lookForSlicers().then(() => (looking = false));
        },
      }),
      actions.register({
        id: 'print.showFile',
        label: () => 'export.show',
        palette: false,
        enabled: () => file !== null,
        run: () => void (file !== null && core.showExport(file)),
      }),
      // F-903: the form that every mode has for it.
      actions.register({
        id: 'print.done',
        label: () => 'printDialog.record',
        title: () => 'printDialog.recordTitle',
        params: () => ({ what }),
        palette: false,
        run: () => {
          close();
          actions.run('part' in of ? `print.record.${of.part}` : `plate.record.${of.plate}`);
        },
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });
</script>

<Modal labelledby="print-title" onclose={close} class="print">
  <div class="frame">
    <header>
      <h2 id="print-title">{t('printDialog.title', { what })}</h2>
      <p>{t('printDialog.about')}</p>
    </header>

    <div class="body">
      {#if job}
        <figure>
          {#if shown?.png}
            <img src={`data:image/png;base64,${shown.png}`} alt={t('printDialog.picture', { what })} />
          {:else}
            <div class="blank">{#if shown}{t('testPiece.noPicture')}{:else}<Working busy />{/if}</div>
          {/if}
          {#if job.support_grams > 0 || job.brim}
            <figcaption>
              <span class="key part">{t('printDialog.key.part')}</span>
              {#if job.support_grams > 0}<span class="key support">{t('printDialog.key.support')}</span>{/if}
              {#if job.brim}<span class="key brim">{t('printDialog.key.brim')}</span>{/if}
            </figcaption>
          {/if}
        </figure>
      {:else}
        <div class="blank wide" role="status">
          {#if now?.held}
            <p>{t(whyHeld(of, now.held))}</p>
          {:else if now?.not_sliced}
            <p>{whyNoJob(now.not_sliced)}</p>
            {#if now.not_sliced.detail}<p class="own">{now.not_sliced.detail}</p>{/if}
            <ActionButton id="print.again" variant="text" tone="secondary" />
          {:else if !failed}
            <Working busy text={t('printDialog.slicing')} />
          {/if}
        </div>
      {/if}

      <div class="facts">
        {#if target}
          <dl>
            <div><dt>{t('target.printer')}</dt><dd>{target.printer.name}</dd></div>
            <div><dt>{t('target.nozzleField')}</dt><dd>{nozzleLabel(target.nozzle_mm, target.nozzle_material, t)}</dd></div>
            <div><dt>{t('target.plate')}</dt><dd>{target.plate.name}</dd></div>
            <div><dt>{t('slicing.filament')}</dt><dd>{target.material.name}{#if job}<span class="sub">{job.profile.filament}</span>{/if}</dd></div>
          </dl>
        {/if}
        {#if job}
          <dl title={sliceTitle(job)}>
            <div><dt>{t('slicing.time')}</dt><dd data-testid="print-time">{printTime(job.time_s)}</dd></div>
            <div><dt>{t('printDialog.uses')}</dt><dd>{filament(job.grams)}</dd></div>
            <div><dt>{t('slicing.supports')}</dt><dd>{supportText(job)}</dd></div>
            {#if job.cost}<div><dt>{t('slicing.cost')}</dt><dd>{money(job.cost)}</dd></div>{/if}
          </dl>
          <p class="note" title={sliceTitle(job)}>{slicedBy(job)}</p>
          {#if bare}<p class="note warns" data-bare>{bare}</p>{/if}
          {#each warns as warning (warning)}<p class="note warns" data-print-warning>{warning}</p>{/each}
          {#if accepted.length > 0}<p class="note warns">{t('printDialog.accepted', { checks: accepted.join(', ') })}</p>{/if}
          <p class="look">{t('printDialog.look')}</p>
        {/if}
      </div>
    </div>

    <footer>
      {#if core.slicer.looked && !core.slicer.connect}
        <div class="say" data-testid="no-connect">
          <p>{t('printDialog.noConnect')}</p>
          <div class="acts"><ActionButton id="print.getConnect" variant="text" tone="secondary" /><ActionButton id="print.look" variant="text" tone="secondary" /></div>
        </div>
      {/if}
      {#if answer?.error}
        <EditResultLine result={answer} />
      {:else if file !== null}
        <div class="say" role="status" data-testid="print-sent">
          {#if sent}<p><strong>{t('printDialog.sent')}</strong></p>{/if}
          <p class={{ warns: notSent !== null }} title={notSent?.message}>{t(sent ? 'printDialog.sentHelp' : 'printDialog.notSent')}</p>
          <div class="acts"><ActionButton id="print.showFile" variant="text" tone="secondary" /><ActionButton id="print.done" variant="text" tone="secondary" /></div>
        </div>
      {/if}
      {#if failed && core.failure}<Notice failure={core.failure} dismiss={false} />{/if}
      <div class="buttons">
        <Working busy={starting} />
        <ActionButton id="print.close" variant="text" tone="secondary" />
        <ActionButton id="print.start" variant="text" tone={sent ? 'secondary' : 'primary'} />
      </div>
    </footer>
  </div>
</Modal>

<style>
  :global(.modal.print) {
    width: min(860px, calc(100vw - 32px));
    max-width: none;
    max-height: calc(100vh - 40px);
  }
  .frame {
    display: flex;
    flex-direction: column;
    max-height: calc(100vh - 42px);
  }
  header {
    padding: 14px 18px 12px;
    display: grid;
    gap: 6px;
    border-bottom: 1px solid var(--divider);
  }
  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  header p,
  .note {
    color: var(--muted);
  }
  .body {
    flex: 1;
    overflow: auto;
    padding: 14px 18px;
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    gap: 14px 20px;
  }
  figure,
  .wide {
    flex: 1 1 400px;
    margin: 0;
  }
  img,
  .blank {
    display: block;
    box-sizing: border-box;
    width: 100%;
    aspect-ratio: 4 / 3;
    border-radius: 8px;
    background: var(--viewport);
  }
  img {
    object-fit: contain;
    padding: 6px;
  }
  .blank {
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 10px;
    padding: 18px;
    text-align: center;
    color: var(--muted);
  }
  .own {
    font-size: 12px;
    max-width: 48ch;
  }
  figcaption {
    margin-top: 6px;
    display: flex;
    flex-wrap: wrap;
    gap: 2px 14px;
    font-size: 12px;
    color: var(--muted);
  }
  /* The colours the core draws the lines in (acw-picture, plate.rs). */
  .key::before {
    content: '';
    display: inline-block;
    width: 9px;
    height: 9px;
    margin-right: 5px;
    border-radius: 2px;
    background: var(--key);
  }
  .key.part {
    --key: #b0cbec;
  }
  .key.support {
    --key: #f09e42;
  }
  .key.brim {
    --key: #8092a8;
  }
  .facts {
    flex: 1 1 250px;
    display: grid;
    gap: 8px;
  }
  dl {
    margin: 0;
    font-variant-numeric: tabular-nums;
  }
  dl + dl {
    padding-top: 6px;
    border-top: 1px solid var(--card-line);
  }
  dl div {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    padding: 2px 0;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
    text-align: right;
    overflow-wrap: anywhere;
  }
  .sub {
    display: block;
    font-size: 12px;
    color: var(--muted);
  }
  .note {
    font-size: 12px;
  }
  .warns {
    color: var(--warn);
  }
  .look {
    font-size: 12px;
    padding: 7px 9px;
    border-radius: 6px;
    background: var(--sunken);
  }
  footer {
    padding: 10px 18px 14px;
    display: grid;
    gap: 8px;
    border-top: 1px solid var(--divider);
  }
  .say {
    display: grid;
    gap: 5px;
  }
  .say strong {
    font-weight: 600;
  }
  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
