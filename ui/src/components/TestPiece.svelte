<script lang="ts">
  // The form of a test piece (F-513; docs/architecture.md, "Test pieces"): a
  // small block round one hole or joint, printed before the whole part. The
  // user picks what to try, sees the blocks as they lie on the plate and what
  // they take to print, and opens them in the slicer. After the print, "I
  // printed it" records it, and the record asks how it fits (F-904). The core
  // cuts the blocks, finds the other side of a joint and says why there is no
  // test piece. The tools behind the buttons are `never_ai`, so nothing here
  // is in the right-click menu (AC-23), and nothing prints by itself (F-810).
  import { getContext, onDestroy, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { EditResult, SideId, TestPieceChoice, TestPieceView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { capitalised, fitKind } from '../lib/fits';
  import { t } from '../lib/i18n/index.svelte';
  import { featureName, partName } from '../lib/names.svelte';
  import { supportNote } from '../lib/plates';
  import { openInSlicerText, pickSlicer } from '../lib/project-actions';
  import { filament, isBare, printTime, slicedBy, sliceTitle, supportSettings, supportTitle, whyNotSliced } from '../lib/slicing';
  import { howToTry, sideKey, TEST_PIECE, tryable } from '../lib/test-piece';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import ExportAnswer from './ExportAnswer.svelte';
  import Modal from './Modal.svelte';
  import Notice from './Notice.svelte';
  import Working from './Working.svelte';

  let { part, feature }: { part: string; feature: string | null } = $props();

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');
  const actions = getContext<Actions>('actions');

  const choices = $derived(tryable(core.parts.find((p) => p.id === part)));
  /** The hole or joint the user picked here, and the other side they picked for it. */
  let picked = $state<string | null>(untrack(() => feature));
  let mate = $state<SideId | null>(null);
  const tried = $derived(choices.find((f) => f.id === picked)?.id ?? choices[0]?.id ?? null);
  const choice = $derived<TestPieceChoice | null>(tried === null ? null : { part, feature: tried, ...(mate ? { with: mate } : {}) });

  /** The core's last answer, whether a newer one is on its way, and which question it was. */
  let piece = $state.raw<TestPieceView | null>(null);
  let asking = $state(true);
  let asked = 0;

  /** What the last file was written of from this form: its answer says nothing of another choice. */
  let sent = $state<string | null>(null);
  const answers = $derived(sent !== null && sent === JSON.stringify(choice));

  let recording = $state(false);
  /** Why the print was not recorded. */
  let refused = $state.raw<EditResult | null>(null);
  /** The core did not take what was asked for last; `core.failure` says why. */
  let failed = $state(false);

  /** Something to print, and nothing newer on its way. */
  const ready = $derived(piece !== null && piece.error === null && !asking);
  const slicing = $derived(ready ? core.slicing.test_piece : null);
  const noSlicer = $derived(ready && core.slicing.on && core.slicer.looked && core.slicer.in_use === null && core.slicer.found.length === 0);
  const other = $derived(piece?.others.find((side) => side.part === mate?.part && side.feature === mate.feature) ?? piece?.others[0]);
  /** How to try what is on the plate, each way said once. */
  const ways = $derived([...new Set((piece?.tries ?? []).map(({ kind }) => howToTry(kind)))]);
  const named = $derived({ part: partName(part), feature: tried === null ? '' : featureName(part, tried) });

  const sideName = (side: SideId): string => t('testPiece.side', { part: partName(side.part), feature: featureName(side.part, side.feature) });
  const blockName = ({ part, feature }: { part: string; feature: string | null }): string => (feature === null ? partName(part) : sideName({ part, feature }));
  const supports = $derived(supportNote((piece?.blocks ?? []).map((block) => ({ name: blockName(block), supports: block.supports }))));

  // Another choice asks the core, and so does another version of the model:
  // the block is cut out of the part as it is now.
  const about = $derived(JSON.stringify([core.project?.revision, choice]));
  $effect(() => {
    void about;
    untrack(() => {
      const ticket = (asked += 1);
      asking = true;
      refused = null;
      void core.testPiece(choice).then((answer) => {
        if (ticket !== asked) return;
        piece = answer;
        failed = answer === null && choice !== null;
        asking = false;
      });
    });
  });
  // The slicer has nothing more to work out once the form is closed.
  onDestroy(() => {
    asked += 1;
    void core.testPiece(null);
  });

  function close(): void {
    if (view.dialog === 'testPiece') view.closeDialog();
  }

  function pick(id: string): void {
    picked = id;
    mate = null;
  }

  async function send(open: boolean): Promise<void> {
    if (!choice) return;
    sent = JSON.stringify(choice);
    await core.exportTestPiece(choice, open, t(open ? 'testPiece.open' : 'testPiece.save', named));
    failed = core.exported?.part !== TEST_PIECE;
  }

  /** Records the print of what the form shows, and asks how it fits where the prints of its part are. */
  async function printed(): Promise<void> {
    if (!choice || recording) return;
    recording = true;
    const result = await core.edit('record_test_piece', choice, t('testPiece.recorded', named));
    recording = false;
    refused = result && !result.ok ? result : null;
    failed = result === null;
    if (!result?.ok) return;
    close();
    const [first] = (result.measure as unknown as { records: { record: number; part: string }[] }).records;
    if (!first) return;
    await core.selectTarget({ part: { part: first.part } }, false);
    view.show({ part: first.part, print: first.record });
  }

  $effect.pre(() => {
    const idle = () => ready && core.exporting === null && !recording;
    const removes = [
      actions.register({
        id: 'testPiece.open',
        label: () => 'testPiece.open',
        params: () => named,
        palette: false,
        enabled: idle,
        run: () => void send(true),
      }),
      actions.register({ id: 'testPiece.save', label: () => 'testPiece.saveFile', title: () => 'testPiece.saveTitle', palette: false, enabled: idle, run: () => void send(false) }),
      actions.register({
        id: 'testPiece.printed',
        label: () => 'testPiece.printed',
        title: () => 'testPiece.printedTitle',
        palette: false,
        enabled: () => ready && !recording && core.pendingChange === null,
        run: () => void printed(),
      }),
      actions.register({ id: 'testPiece.close', label: () => 'testPiece.close', palette: false, run: close }),
      // What the answer below the picture offers for the file (F-509).
      actions.register({
        id: `slicer.pick.${TEST_PIECE}`,
        label: () => 'slicer.pick',
        palette: false,
        enabled: idle,
        run: () =>
          void pickSlicer(core).then((chosen) => {
            if (chosen) void send(true);
          }),
      }),
      actions.register({
        id: `export.show.${TEST_PIECE}`,
        label: () => 'export.show',
        palette: false,
        enabled: () => answers && core.exportedFile(TEST_PIECE) !== null,
        run: () => {
          const file = core.exportedFile(TEST_PIECE);
          if (file) void core.showExport(file);
        },
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  /** A block's size as it lies: along the plate both ways, then its height. */
  const size = (mm: readonly number[]): string => mm.map((v) => String(Number(v.toFixed(1)))).join(' × ');
</script>

<Modal labelledby="test-piece-title" onclose={close} class="test-piece">
  <div class="frame">
    <header>
      <h2 id="test-piece-title">{t('testPiece.title')}</h2>
      <p>{t('testPiece.about')}</p>
      <div class="picks">
        <label>
          <span>{t('testPiece.what', { part: partName(part) })}</span>
          <select value={tried} disabled={choices.length === 0} onchange={(event) => pick(event.currentTarget.value)}>
            {#each choices as one (one.id)}<option value={one.id}>{featureName(part, one.id)}</option>{/each}
          </select>
        </label>
        {#if other && piece && piece.others.length > 1}
          <label>
            <span>{t('testPiece.with')}</span>
            <select value={sideKey(other)} onchange={(event) => (mate = piece?.others.find((side) => sideKey(side) === event.currentTarget.value) ?? null)}>
              {#each piece.others as side (sideKey(side))}<option value={sideKey(side)}>{sideName(side)}</option>{/each}
            </select>
          </label>
        {/if}
      </div>
    </header>

    <div class="body" aria-busy={asking}>
      {#if choices.length === 0}
        <p class="empty">{t('testPiece.whyNone')}</p>
      {:else if piece?.error}
        <EditResultLine result={{ ok: false, measure: {}, warnings: [], affected: [], rebuilt: [], moves: [], error: piece.error }} />
      {:else if piece}
        <div class="blocks">
          {#each piece.blocks as block (sideKey({ part: block.part, feature: block.feature ?? '' }))}
            <figure data-block={block.part}>
              {#if block.png}<img src={`data:image/png;base64,${block.png}`} alt={t(block.feature === null ? 'testPiece.whole' : 'testPiece.picture', { part: partName(block.part) })} />{:else}<div class="blank">{t('testPiece.noPicture')}</div>{/if}
              <figcaption>
                <span class="name">{blockName(block)}</span>
                <span class="size">{t('testPiece.size', { size: size(block.size_mm) })}</span>
              </figcaption>
            </figure>
          {/each}
        </div>
        <div class="facts">
          <dl>
            <div>
              <dt>{t('testPiece.tries')}</dt>
              <dd>{#each piece.tries as one (sideKey(one))}<span>{capitalised(fitKind(one.kind))}{one.size ? ` ${one.size}` : ''}</span>{/each}</dd>
            </div>
            {#if slicing?.sliced}
              <div title={sliceTitle(slicing.sliced)}><dt>{t('slicing.time')}</dt><dd data-testid="test-piece-time">{printTime(slicing.sliced.time_s)}</dd></div>
              <div title={sliceTitle(slicing.sliced)}><dt>{t('slicing.filament')}</dt><dd>{filament(slicing.sliced.grams)}</dd></div>
            {/if}
          </dl>
          {#if slicing?.sliced}
            <p class="note">{slicedBy(slicing.sliced)}</p>
          {:else if slicing?.not_sliced}
            <p class="note" title={slicing.not_sliced.detail}>{whyNotSliced(slicing.not_sliced, 'plate')}</p>
          {:else if slicing}
            <p class="note" role="status">{t('slicing.waiting')}</p>
          {:else if noSlicer}
            <p class="note">{t('slicing.noSlicer')}</p>
          {/if}
          {#if supports}<p class="note" title={supportTitle(supports.how)}>{supports.text} {supportSettings(core.slicer)}</p>{/if}
          {#if slicing && isBare(slicing.supports, slicing.sliced)}<p class="note warns" data-bare>{t('slicing.bare')}</p>{/if}
          {#if piece.left_out}<p class="note warns">{t('testPiece.leftOut', { side: sideName(piece.left_out) })}</p>{/if}
          <h3>{t('testPiece.how')}</h3>
          {#each ways as way (way)}<p>{t(way)}</p>{/each}
          <p>{t('testPiece.after', { part: partName(part) })}</p>
        </div>
      {/if}
    </div>

    <footer>
      {#if answers && (core.exporting === TEST_PIECE || core.exported?.part === TEST_PIECE)}
        <div class="answer"><ExportAnswer part={TEST_PIECE} madeAs={part} supportsAs={supports} /></div>
      {/if}
      {#if refused}<EditResultLine result={refused} />{/if}
      {#if failed && core.failure}<Notice failure={core.failure} dismiss={false} />{/if}
      <div class="buttons">
        <Working busy={asking} text={t('testPiece.cutting')} />
        <ActionButton id="testPiece.close" variant="text" tone="secondary" />
        <ActionButton id="testPiece.save" variant="text" tone="secondary" />
        <ActionButton id="testPiece.printed" variant="text" tone="secondary" />
        <ActionButton id="testPiece.open" variant="text" tone="primary">{openInSlicerText(core)}</ActionButton>
      </div>
    </footer>
  </div>
</Modal>

<style>
  :global(.modal.test-piece) {
    width: min(720px, calc(100vw - 32px));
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
    gap: 8px;
    border-bottom: 1px solid var(--divider);
  }
  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }
  h3 {
    margin: 10px 0 0;
    font-size: 13px;
    font-weight: 600;
  }
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  header p,
  .note,
  .empty {
    color: var(--muted);
  }
  .picks {
    display: flex;
    flex-wrap: wrap;
    gap: 8px 16px;
  }
  .picks label {
    display: grid;
    gap: 3px;
    min-width: 0;
    flex: 1 1 220px;
  }
  .picks span {
    font-size: 12px;
    color: var(--muted);
  }
  select {
    width: 100%;
    font: inherit;
    padding: 5px 6px;
    border: 1px solid var(--input-border);
    border-radius: 6px;
    background: var(--card);
    color: var(--text);
  }
  .body {
    flex: 1;
    min-height: 210px;
    overflow: auto;
    padding: 14px 18px;
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    gap: 14px 18px;
  }
  .body[aria-busy='true'] > :global(*) {
    opacity: 0.6;
  }
  .blocks {
    flex: 1 1 300px;
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
  }
  figure {
    flex: 1 1 140px;
    max-width: 300px;
    margin: 0;
  }
  img,
  .blank {
    display: block;
    width: 100%;
    aspect-ratio: 1;
    border-radius: 8px;
    background: var(--viewport);
  }
  .blank {
    display: grid;
    place-content: center;
    font-size: 12px;
    color: var(--muted);
  }
  figcaption {
    margin-top: 5px;
    display: grid;
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .size {
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .facts {
    flex: 1 1 240px;
    display: grid;
    gap: 6px;
  }
  dl {
    margin: 0;
    font-variant-numeric: tabular-nums;
  }
  dl div {
    display: flex;
    justify-content: space-between;
    gap: 10px;
    padding: 2px 0;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
    text-align: right;
  }
  dd span {
    display: block;
  }
  .note {
    font-size: 12px;
  }
  .note.warns {
    color: var(--warn);
  }
  footer {
    padding: 10px 18px 14px;
    display: grid;
    gap: 8px;
    border-top: 1px solid var(--divider);
  }
  .answer {
    display: grid;
    gap: 4px;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
