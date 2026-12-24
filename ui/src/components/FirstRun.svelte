<script lang="ts">
  // The first-run guide (spec section 7, "First run"; NF-18, AC-16): four
  // steps from the first start to a motor mount the user can print. It is
  // no dialog: every panel stays usable beside it. The two steps that set
  // the app up, and every step while no project is open, show as a card over
  // the viewport. With a project open, the other two are a strip above the
  // model that names the one thing to do next. What is done comes from the
  // core's slices (lib/first-run.ts), so it follows what the user does
  // elsewhere too. The step in view changes only on a click, so nothing
  // jumps away under the user.
  import { getContext, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { Failure, SavedCoupon } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import {
    calibrated,
    canMoveFits,
    couponPair,
    firstOpenStep,
    firstPart,
    GUIDE_STEPS,
    minutesTaken,
    mountRequest,
    mountStage,
    stepDone,
    type GuideStep,
  } from '../lib/first-run';
  import { failureMessage, t, type MessageKey } from '../lib/i18n/index.svelte';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import FirstRunModel from './FirstRunModel.svelte';
  import Icon from './Icon.svelte';
  import PrintersSection from './PrintersSection.svelte';
  import ReportLink from './ReportLink.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');

  let step = $state<GuideStep>(untrack(() => firstOpenStep(core)));
  const stage = $derived(mountStage(core));
  const part = $derived(firstPart(core));
  /** The app looked for a slicer and found none, so nothing shows the part yet (F-509). */
  const noSlicer = $derived(core.slicer.looked && core.slicer.in_use === null);
  /** The setup steps need room; the others only say what to do next. */
  const card = $derived(step === 'printer' || step === 'model' || core.project === null);
  const printer = $derived(core.printers.printers.find((p) => p.id === core.printers.default)?.profile?.name ?? '');
  const pair = $derived(couponPair(core));
  const pairNames = $derived({
    printer: core.fits.printers.find((p) => p.id === pair.printer)?.name ?? pair.printer,
    material: core.fits.materials.find((m) => m.id === pair.material)?.name ?? pair.material,
  });
  const fitsDone = $derived(calibrated(core));

  /** The next step, or the end of the guide after the last one. */
  function go(): void {
    const next = GUIDE_STEPS[GUIDE_STEPS.indexOf(step) + 1];
    if (next) step = next;
  }

  /** Keeps the printer the list shows as picked, then goes on. */
  async function usePrinter(): Promise<void> {
    if (core.firstRun.printer_picked || (await core.setDefaultPrinter(core.printers.default))) go();
  }

  let coupon = $state<{ saving: boolean; saved: SavedCoupon | null; failure: Failure | null }>({
    saving: false,
    saved: null,
    failure: null,
  });

  async function saveCoupon(): Promise<void> {
    coupon = { saving: true, saved: null, failure: null };
    const saved = await core.saveCoupon(t('calibration.dialogTitle'), t('calibration.dialogFilter'));
    coupon = { saving: false, saved: saved || null, failure: saved === false ? core.failure : null };
  }

  function showChecks(): void {
    if (part) view.show({ part: part.id, check: null });
  }

  // Every button is a registered action (NF-20). They act on the step in
  // view, so they live here; the palette opens and closes the guide.
  $effect.pre(() => {
    const removes = [
      ...GUIDE_STEPS.map((id) =>
        actions.register({
          id: `firstRun.step.${id}`,
          label: () => `firstRun.step.${id}`,
          palette: false,
          pressed: () => step === id,
          run: () => (step = id),
        }),
      ),
      actions.register({
        id: 'firstRun.usePrinter',
        label: () => 'firstRun.usePrinter',
        params: () => ({ printer }),
        palette: false,
        enabled: () => printer !== '',
        run: () => void usePrinter(),
      }),
      actions.register({
        id: 'firstRun.next',
        label: () => 'firstRun.next',
        palette: false,
        enabled: () => stepDone(step, core),
        run: go,
      }),
      actions.register({
        id: 'firstRun.toModel',
        label: () => 'firstRun.toModel',
        palette: false,
        run: () => (step = 'model'),
      }),
      actions.register({
        id: 'firstRun.write',
        label: () => 'firstRun.write',
        title: () => 'firstRun.writeTitle',
        palette: false,
        enabled: () => stage === 'ask',
        run: () => view.writeRequest(mountRequest()),
      }),
      actions.register({
        id: 'firstRun.checks',
        label: () => 'firstRun.checks',
        palette: false,
        enabled: () => part !== null,
        run: showChecks,
      }),
      actions.register({
        id: 'firstRun.coupon',
        label: () => 'calibration.saveCoupon',
        title: () => 'calibration.saveCouponTitle',
        palette: false,
        enabled: () => !coupon.saving,
        run: () => void saveCoupon(),
      }),
      actions.register({
        id: 'firstRun.results',
        label: () => 'firstRun.results',
        title: () => 'calibration.startTitle',
        params: () => pairNames,
        palette: false,
        run: () => view.openCalibration(pair.printer, pair.material),
      }),
      actions.register({
        id: 'firstRun.finish',
        label: () => 'firstRun.finish',
        title: () => 'firstRun.closeTitle',
        palette: false,
        run: () => actions.run('firstRun.close'),
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  const HEADINGS: Record<GuideStep, MessageKey> = {
    printer: 'firstRun.printer.title',
    model: 'firstRun.model.title',
    part: 'firstRun.part.title',
    coupon: 'firstRun.coupon.title',
  };
</script>

{#snippet rail()}
  <ol class="rail" aria-label={t('firstRun.steps')}>
    {#each GUIDE_STEPS as id, i (id)}
      {@const done = stepDone(id, core)}
      <li data-done={done} data-current={step === id}>
        <ActionButton id={`firstRun.step.${id}`} variant="text">
          <span class="mark" aria-hidden="true">{#if done}<Icon name="check" size={12} />{:else}{i + 1}{/if}</span>
          <span class="name">{t(`firstRun.step.${id}`)}</span>
          {#if done}<span class="unseen">{t('firstRun.stepDone')}</span>{/if}
        </ActionButton>
      </li>
    {/each}
  </ol>
{/snippet}

{#snippet mount()}
  <p class="hint" role="status" data-stage={stage}>
    {#if stage === 'done'}
      {t(noSlicer ? 'firstRun.stage.doneNoSlicer' : 'firstRun.stage.done')}
      {#if core.firstRun.printable_s !== null}
        {t('firstRun.took', { minutes: minutesTaken(core.firstRun.printable_s) })}
      {/if}
    {:else}
      {t(`firstRun.stage.${stage}`)}
    {/if}
  </p>
  <div class="buttons">
    {#if stage === 'project'}
      <ActionButton id="project.new" variant="text" tone="primary" />
    {:else if stage === 'model'}
      <ActionButton id="firstRun.toModel" variant="text" tone="primary" />
    {:else if stage === 'ask'}
      <ActionButton id="firstRun.write" variant="text" tone="primary" />
    {:else if stage === 'checking' || stage === 'unchecked' || stage === 'fix'}
      <ActionButton id="firstRun.checks" variant="text" tone="secondary" />
    {:else if (stage === 'save' || stage === 'done') && part && actions.has(`slicer.open.${part.id}`)}
      <!-- F-509: without a slicer the file is written all the same, and the part's row says what to do with it. -->
      {#key part.id}
        <ActionButton id={`slicer.open.${part.id}`} variant="text" tone={stage === 'save' ? 'primary' : 'secondary'} />
      {/key}
    {/if}
    {#if stepDone('part', core)}
      <ActionButton id="firstRun.next" variant="text" tone={stage === 'done' ? 'primary' : 'secondary'} />
    {/if}
  </div>
{/snippet}

{#snippet print()}
  <p class="hint" role="status">
    {#if fitsDone}
      {t(canMoveFits(core) ? 'firstRun.coupon.move' : 'firstRun.coupon.done', pairNames)}
    {:else if coupon.failure}
      <span class="bad">{failureMessage(coupon.failure.code)} {coupon.failure.detail}</span>
    {:else if coupon.saving}
      {t('calibration.building')}
    {:else}
      {t(coupon.saved ? 'firstRun.coupon.saved' : 'firstRun.coupon.about', pairNames)}
    {/if}
  </p>
  {#if !fitsDone && coupon.failure}<ReportLink />{/if}
  <div class="buttons">
    {#if fitsDone}
      {#if canMoveFits(core)}<ActionButton id="firstRun.checks" variant="text" tone="secondary" />{/if}
    {:else}
      <ActionButton id="firstRun.coupon" variant="text" tone={coupon.saved ? 'secondary' : 'primary'} />
      <ActionButton id="firstRun.results" variant="text" tone={coupon.saved ? 'primary' : 'secondary'} />
    {/if}
    <ActionButton id="firstRun.finish" variant="text" tone={fitsDone ? 'primary' : 'secondary'} />
  </div>
{/snippet}

{#if card}
  <div class="over">
    <section class="guide card" aria-labelledby="first-run-title">
      <header>
        <h2 id="first-run-title">{t('firstRun.title')}</h2>
        <ActionButton id="firstRun.close"><Icon name="close" /></ActionButton>
      </header>
      {@render rail()}
      <div class="body">
        <h3>{t(HEADINGS[step])}</h3>
        {#if step === 'printer'}
          <p class="about">{t('firstRun.printer.about')}</p>
          <PrintersSection scope="firstRun.printers" />
        {:else if step === 'model'}
          <p class="about">{t('firstRun.model.about')}</p>
          <FirstRunModel />
        {:else if step === 'part'}
          <p class="about">{t('firstRun.part.about')}</p>
          {@render mount()}
        {:else}
          {@render print()}
        {/if}
      </div>
      {#if step === 'printer' || step === 'model'}
        <footer>
          {#if step === 'printer'}
            <ActionButton id="firstRun.usePrinter" variant="text" tone="primary" />
          {:else}
            <ActionButton id="settings.section.providers" variant="text" />
            <span class="spacer"></span>
            <ActionButton id="firstRun.next" variant="text" tone="primary" />
          {/if}
        </footer>
      {/if}
    </section>
  </div>
{:else}
  <section class="strip" aria-label={t('firstRun.title')}>
    <div class="line">
      {@render rail()}
      <ActionButton id="firstRun.close"><Icon name="close" /></ActionButton>
    </div>
    <div class="line now">
      {#if step === 'part'}{@render mount()}{:else}{@render print()}{/if}
    </div>
  </section>
{/if}

<style>
  .over {
    position: absolute;
    inset: 0;
    display: flex;
    justify-content: center;
    align-items: flex-start;
    padding: 24px 16px;
    overflow: hidden auto;
    z-index: 8;
    pointer-events: none;
  }
  .guide {
    width: min(600px, 100%);
    max-height: 100%;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    box-shadow: var(--elev-2);
    pointer-events: auto;
  }
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 6px 6px 16px;
    background: var(--card-head);
    border-bottom: 1px solid var(--divider);
  }
  h2 {
    flex: 1;
    margin: 0;
    font-size: 14px;
    font-weight: 600;
  }
  h3 {
    margin: 0 0 4px;
    font-size: 14px;
    font-weight: 600;
  }
  .guide .rail {
    padding: 8px 10px;
    border-bottom: 1px solid var(--divider);
  }
  .body {
    min-height: 0;
    padding: 14px 16px;
    overflow: hidden auto;
  }
  .about {
    margin: 0 0 12px;
    color: var(--muted);
  }
  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    padding: 10px 16px;
    border-top: 1px solid var(--divider);
  }
  .spacer {
    flex: 1;
  }
  .rail {
    container-type: inline-size;
    display: flex;
    flex-wrap: wrap;
    gap: 2px 4px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .rail :global(.tb) {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--muted);
  }
  .rail [data-current='true'] :global(.tb) {
    color: var(--text);
    font-weight: 600;
  }
  .mark {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    border: 1px solid var(--input-border);
    font-size: 11px;
    font-weight: 600;
  }
  [data-current='true'] .mark {
    border-color: var(--accent);
    color: var(--accent);
  }
  [data-done='true'] .mark {
    border-color: transparent;
    background: var(--ok-soft);
    color: var(--ok);
  }
  .strip {
    flex: none;
    display: flex;
    flex-direction: column;
    padding: 4px 6px 8px 8px;
    background: var(--panel);
    border-bottom: 1px solid var(--border);
  }
  .line {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .line .rail {
    flex: 1;
  }
  .now {
    flex-wrap: wrap;
    gap: 6px 12px;
    padding: 2px 8px 0 10px;
  }
  .hint {
    flex: 1 1 260px;
    margin: 0;
    overflow-wrap: anywhere;
  }
  .guide .hint {
    margin-bottom: 12px;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .bad {
    color: var(--bad);
  }
  /* In a narrow window only the step in view keeps its name on screen. */
  @container (max-width: 440px) {
    li:not([data-current='true']) .name {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }
  }
  .unseen {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
