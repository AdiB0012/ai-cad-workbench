<script lang="ts">
  // The issues panel's checks (F-504, F-802): each part's results against
  // its target, with green, yellow and red badges. A finding that names
  // faces has a Show button, which selects them and frames them in the
  // viewport. A note, such as a sharp corner, shows one too, but leaves the
  // part green. A warning and a failure have a Fix button, which looks for
  // what helps; the card over the model shows it (F-505). "Optimize for
  // printing" beside the part's name does all of it at once. The checks that found nothing of their kind, such as no
  // bridge, share one line. A check that could not run shows an empty badge
  // and why.
  // A part whose holes take their size from a default fit table, or from
  // another calibration than the one in Settings, shows a note with the one
  // click that moves what is made for that printer and material to the
  // user's calibration (F-501). A hole or a joint whose correction from a
  // print was made at another size has a note too (F-904), and so has a bought
  // component whose sizes nobody has measured (F-414). A warning, never a failure, has an Accept
  // button: the user may print the part as it is, such as with supports, and
  // the row then says so and takes it back (F-900). Of a whole part the user can
  // say that they print it with supports: then what supports hold, also a place
  // that starts in mid-air, is no open finding, and a row of the part says so and
  // takes it back. The first row says how the part lies on the
  // plate, which every check goes by, and which way prints better (F-506).
  // A part that is too big for its printer has a button that splits it, and so
  // has a piece of one (F-803).
  // "Why?" tells where a check's limits come from (F-208).
  // What a new target did to the parts is listed above them (F-805), and in
  // Assemble mode what holds for the assembly as a whole.
  // The core checks; the panel only shows its checks slice.
  import { getContext, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import {
    acceptedLine,
    checkName,
    checksBroke,
    checksError,
    foundNothing,
    notCheckedDetail,
    resultDetail,
    resultLabel,
    showFaces,
    statusName,
    type Accepting,
  } from '../lib/checks';
  import { unmeasuredText } from '../lib/component-text';
  import type { CheckName, CheckResult, ComponentNote, EditResult, FitFlag, PartChecks } from '../lib/core';
  import { balanceRows } from '../lib/balance';
  import type { CoreState } from '../lib/core-state.svelte';
  import { fitsDetail, fitsLabel, fitsStep, openCalibrationOf, waitingDetail } from '../lib/fits';
  import { FIX_CARD_PX, fixable } from '../lib/fixes';
  import { Gradual } from '../lib/gradual.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { partName } from '../lib/names.svelte';
  import { isMade } from '../lib/references';
  import { betterWay, showsOrientation } from '../lib/orientation';
  import { isTooBig, wholeOf } from '../lib/pieces';
  import { supportSettings } from '../lib/slicing';
  import { jumpTo } from '../lib/reveal';
  import { madeForLine } from '../lib/target';
  import type { View } from '../lib/view.svelte';
  import { registerWithSupports, withSupportsId } from '../lib/with-supports';
  import AcceptForm from './AcceptForm.svelte';
  import ActionButton from './ActionButton.svelte';
  import AssemblyChecks from './AssemblyChecks.svelte';
  import EditResultLine from './EditResultLine.svelte';
  import PartOrientation from './PartOrientation.svelte';
  import ReportLink from './ReportLink.svelte';
  import SplitAnswer from './SplitAnswer.svelte';
  import TargetChange from './TargetChange.svelte';
  import WhyAnswer from './WhyAnswer.svelte';

  const actions = getContext<Actions>('actions');
  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');

  /** What says that a part was not checked: it has no shape, or no printer to check it for. */
  const NOT_CHECKED: (string | undefined)[] = ['no_shape', 'no_target', 'bought'];
  /** The parts with something to check. One that only holds a file to design around, or is bought, is made nowhere, so it needs neither (F-704, F-404). */
  const checks = $derived(
    core.checks.filter(
      ({ part, error }) => !NOT_CHECKED.includes(error?.code) || !core.parts.some((one) => one.id === part && !isMade(one)),
    ),
  );
  const list = new Gradual(() => checks.length);

  const showId = (part: string, result: CheckResult) => `checks.show.${part}.${result.check}`;
  /**
   * The part's badge: a warning or a failure shows whatever else ran; a
   * check that could not run keeps a pass from showing green, and a note
   * does not.
   */
  const partBadge = ({ worst, not_checked }: PartChecks) => {
    if (worst === 'warn' || worst === 'fail') return worst;
    return worst !== null && not_checked.length === 0 ? 'pass' : 'none';
  };
  const acceptedOf = (part: PartChecks, check: CheckName) => part.accepted.find((a) => a.check === check);
  /** The split of the part, or of the one it is a piece of. */
  const splitIds = (part: string) => ['run', 'cuts'].map((id) => `split.${id}.${wholeOf(core.parts, part)}`).filter((id) => actions.has(id));
  const shows = (result: CheckResult) => result.status !== 'pass' && (result.faces?.length ?? 0) > 0;

  let root = $state<HTMLElement>();
  /** The parts whose ways to lie on the plate show side by side. */
  const compared = $state<Record<string, boolean | undefined>>({});

  // The part's checks, or one check's row, that a click on a blocker asked
  // to see (F-906).
  $effect(() => {
    const want = view.reveal;
    if (want === null || typeof want === 'string' || !('check' in want) || !root) return;
    untrack(() => (view.reveal = null));
    list.all();
    void tick().then(async () => {
      if (want.check === 'orientation') {
        // The ways to lie show side by side for who asks to turn the part (F-506).
        compared[want.part] = true;
        await tick();
      }
      const section = [...(root?.querySelectorAll<HTMLElement>('section.part') ?? [])].find((s) => s.dataset.part === want.part);
      const row = want.check ? [...(section?.querySelectorAll<HTMLElement>('li') ?? [])].find((li) => li.dataset.check === want.check) : undefined;
      if (row) jumpTo(row);
      else if (section) jumpTo(section, section.querySelector<HTMLElement>('.head') ?? section);
    });
  });

  /** Why the last move to a calibration was refused, until the model changes. */
  const refused = $derived(core.answer?.tool === 'apply_calibration' && !core.answer.result.ok ? core.answer.result : null);
  let change = $state<TargetChange>();

  /**
   * Moves these targets, or every one without, to the user's calibration.
   * The click is the user's on a `confirm` tool (F-209), as the target
   * picker's Change is; undo takes the move back. The clicked button goes
   * with its row, so the list of what changed takes its focus.
   */
  async function apply(targets?: string[], label = t('edit.applyCalibration')): Promise<void> {
    const button = document.activeElement?.closest('li[data-check="fits"]') ? document.activeElement : null;
    const result = await core.edit('apply_calibration', targets ? { targets } : {}, label, true);
    await tick();
    const lost = document.activeElement === button || document.activeElement === document.body;
    if (button && result?.ok && lost) change?.focus();
  }

  // The move of one calibration's targets: every row on that calibration
  // shares it, named by the first target.
  const applyId = (flag: FitFlag) => `fits.apply.${flag.ready[0]}`;
  $effect.pre(() => {
    const moves = new Map(core.checks.flatMap(({ fits }) => (fits && fits.ready.length > 0 ? [[applyId(fits), fits] as const] : [])));
    const removes = [...moves].map(([id, { ready, ready_corrected, material }]) => {
      const targets = [...ready];
      return actions.register({
        id,
        label: () => (ready_corrected ? 'fits.applyCorrected' : 'fits.apply'),
        title: () => (ready_corrected ? 'fits.applyCorrectedTitle' : 'fits.applyTheseTitle'),
        params: () => ({ material }),
        run: () => void apply(targets, ready_corrected ? t('fits.applyCorrected') : undefined),
      });
    });
    return () => removes.forEach((remove) => remove());
  });

  // A calibration that lacks a value: the click opens it at the piece of
  // the coupon that measures it, for the row's printer and material.
  type Waits = NonNullable<ReturnType<typeof openCalibrationOf>>;
  const restId = ({ printer, material, piece }: Waits) => `fits.rest.${piece}.${printer}/${material}`;
  $effect.pre(() => {
    const waits = new Map(
      core.checks
        .filter(({ fits, made_for }) => fits !== null && fitsStep(fits, made_for) === 'rest')
        .flatMap(({ fits }) => (fits && openCalibrationOf(fits)) ?? [])
        .map((wait) => [restId(wait), wait] as const),
    );
    const removes = [...waits].map(([id, { printer, material, piece }]) =>
      actions.register({
        id,
        label: () => `fits.rest.${piece}`,
        title: () => `fits.restTitle.${piece}`,
        run: () => view.openCalibration(printer, material, piece),
      }),
    );
    return () => removes.forEach((remove) => remove());
  });

  // The move of the whole project and the way to a calibration are actions
  // too (NF-20).
  $effect.pre(() => {
    const removes = [
      actions.register({
        id: 'fits.apply',
        label: () => 'fits.apply',
        title: () => 'fits.applyTitle',
        run: () => void apply(),
        enabled: () => core.checks.some((part) => (part.fits?.ready.length ?? 0) > 0),
      }),
      actions.register({
        id: 'fits.coupon',
        label: () => 'fits.coupon',
        title: () => 'fits.couponTitle',
        run: () => view.openSettings('printers'),
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  // A component whose sizes changed in the library since the part took them
  // (F-402): the click sets it again, which takes the library's for every
  // part that holds it. Undo gives the old ones back.
  const takeId = (note: ComponentNote) => `component.take.${note.component}`;
  const openId = (note: ComponentNote) => `component.library.${note.component}`;
  /** Its name as it is now: a button keeps the action it first got, and an edit may rename the component. */
  const nameNow = ({ component, name }: Pick<ComponentNote, 'component' | 'name'>) =>
    core.checks.flatMap(({ components }) => components).find((note) => note.component === component)?.name ?? name;
  $effect.pre(() => {
    const newer = new Map(
      core.checks.flatMap(({ part, components }) => components.filter((note) => note.newer).map((note) => [takeId(note), { part, note }] as const)),
    );
    const removes = [...newer].map(([id, { part, note }]) => {
      const { component, name, features } = note;
      return actions.register({
        id,
        label: () => 'component.take',
        title: () => 'component.takeTitle',
        params: () => ({ name: nameNow(note) }),
        run: () => void core.edit('set_feature', { part, id: features[0]!, set: { component } }, t('edit.takeComponent', { name })),
      });
    });
    const known = new Map(core.checks.flatMap(({ components }) => components.map((note) => [openId(note), note] as const)));
    for (const [id, { component, name }] of known) {
      removes.push(
        actions.register({
          id,
          label: () => 'component.library',
          title: () => 'component.libraryTitle',
          params: () => ({ name: nameNow({ component, name }) }),
          palette: false,
          run: () => view.openLibrary(component),
        }),
      );
    }
    return () => removes.forEach((remove) => remove());
  });

  // The user's word on a warning (F-900). `accept_warning` is a tool no
  // model may call, and the right-click menu offers none a model may not
  // (AC-23), so these buttons are the only way to it.
  const acceptId = (part: string, check: CheckName) => `checks.accept.${part}.${check}`;
  const withdrawId = (part: string, check: CheckName) => `checks.withdraw.${part}.${check}`;
  const sectionOf = (part: string) => [...(root?.querySelectorAll<HTMLElement>('section.part') ?? [])].find((s) => s.dataset.part === part);
  const rowOf = (part: string, check: CheckName) => sectionOf(part)?.querySelector<HTMLElement>(`li[data-check="${check}"]`);

  /** The open form of the warning the user is accepting. */
  let accepting = $state<Accepting | null>(null);
  /** Why the core refused to take one back, until the model changes. */
  let kept = $state.raw<{ part: string; check: CheckName; result: EditResult; revision: number | undefined } | null>(null);
  const keptFor = (part: string, check: CheckName) =>
    kept?.part === part && kept.check === check && kept.revision === core.project?.revision ? kept.result : null;

  // The form is for the finding that stood in its row when it was opened.
  // After an edit, an undo or an accepted build the row may show a worse one,
  // which the reason was not for, so the form closes. So it does for another
  // project. The core refuses an Accept that was on its way meanwhile, since
  // it names the older revision (AD-16).
  $effect.pre(() => {
    const form = accepting;
    if (!form || form.sending) return;
    if (form.folder === (core.project?.folder ?? '') && form.revision === core.project?.revision) return;
    const held = rowOf(form.part, form.check)?.contains(document.activeElement) === true;
    untrack(() => (accepting = null));
    if (held) void tick().then(() => focusRow(form.part, form.check));
  });

  /** Moves the focus a closed form or a clicked button lost to its row, or to the part once the check found nothing of its kind. */
  function focusRow(part: string, check: CheckName): void {
    if (document.activeElement === document.body) (rowOf(part, check) ?? sectionOf(part))?.focus();
  }

  async function openAccept(part: string, check: CheckName): Promise<void> {
    const [folder, revision] = [core.project?.folder ?? '', core.project?.revision];
    accepting = { part, check, folder, revision, reason: '', sending: false, answer: null };
    list.all();
    await tick();
    // The palette opens it too, wherever the list stands.
    const row = rowOf(part, check);
    row?.scrollIntoView({ block: 'nearest' });
    row?.querySelector<HTMLInputElement>('input')?.focus();
  }

  async function closeAccept(): Promise<void> {
    const form = accepting;
    accepting = null;
    await tick();
    if (form) focusRow(form.part, form.check);
  }

  async function accept(): Promise<void> {
    const form = accepting;
    if (!form || form.sending) return;
    const { part, check } = form;
    const reason = form.reason.trim();
    form.sending = true;
    const label = t('edit.accept', { part: partName(part), check: checkName(check) });
    const done = await core.edit('accept_warning', { part, check, ...(reason ? { reason } : {}) }, label);
    form.sending = false;
    // The answer is for the form that sent it, not one opened since.
    if (accepting !== form) return;
    if (done?.ok) await closeAccept();
    else form.answer = done;
  }

  async function withdraw(part: string, check: CheckName): Promise<void> {
    const result = await core.edit('accept_warning', { part, check, withdraw: true }, t('edit.withdraw', { part: partName(part), check: checkName(check) }));
    kept = result && !result.ok ? { part, check, result, revision: core.project?.revision } : null;
    await tick();
    // The clicked button goes with it, so its row takes the focus.
    focusRow(part, check);
  }

  // Fix… looks for what helps and previews the first of it (F-505). It
  // waits while a change does, as the core does: a fix needs the staged model.
  const fixId = (part: string, check: CheckName) => `checks.fix.${part}.${check}`;
  const fixes = (part: PartChecks, result: CheckResult) => fixable(result) && !acceptedOf(part, result.check);
  /** Whether "Optimize for printing" has something to go by: a finding, or a way to lie that prints better. */
  const improvable = (part: PartChecks) => part.results.some((result) => fixes(part, result)) || betterWay(part.orientation) !== null;
  $effect.pre(() => {
    const removes = core.checks.flatMap((part) =>
      part.results
        .filter((result) => fixes(part, result))
        .map(({ check, faces }) =>
          actions.register({
            id: fixId(part.part, check),
            label: () => 'fix.finding',
            title: () => 'fix.findingTitle',
            params: () => ({ part: partName(part.part), check: checkName(check) }),
            enabled: () => core.pending === 0 && core.pendingChange === null && core.chat.turn === null,
            run: () => {
              // The place shows beside the card, so the preview does too.
              if (faces?.length) view.frame(part.part, faces, FIX_CARD_PX);
              void core.fixFinding(part.part, check);
            },
          }),
        ),
    );
    return () => removes.forEach((remove) => remove());
  });

  // F-208: where a check's limits come from.
  const whyId = (part: string, check: CheckName) => `checks.why.${part}.${check}`;
  /** The checks whose limits the user asked about, by their actions' ids. */
  const asked = $state<Record<string, boolean | undefined>>({});
  $effect.pre(() => {
    const removes = core.checks.flatMap(({ part, results }) =>
      results
        .filter((result) => !foundNothing(result))
        .map(({ check, status }) => {
          const id = whyId(part, check);
          return actions.register({
            id,
            label: () => 'why.ask',
            title: () => 'why.askLimit',
            params: () => ({ part: partName(part), check: checkName(check) }),
            pressed: () => asked[id] === true,
            // A car of thirty parts has hundreds: the palette lists those with a finding.
            palette: status !== 'pass',
            run: () => (asked[id] = !asked[id]),
          });
        }),
    );
    return () => removes.forEach((remove) => remove());
  });
  function endWhy(id: string): void {
    asked[id] = false;
    root?.querySelector<HTMLElement>(`[data-action="${CSS.escape(id)}"]`)?.focus();
  }

  // The card of the fixes took the focus; when it closes, its row has it again.
  let fixing: { part: string; check: CheckName } | null = null;
  $effect(() => {
    const finding = core.fixes?.finding;
    const closed = fixing;
    fixing = finding ? { part: finding.part, check: finding.result.check } : null;
    if (closed && !finding) void tick().then(() => focusRow(closed.part, closed.check));
  });

  $effect.pre(() => {
    const removes = core.checks.flatMap((part) =>
      part.results
        // What the supports of the whole part hold is for that part to take back.
        .filter((result) => result.status === 'warn' && !acceptedOf(part, result.check)?.whole_part)
        .map(({ check }) => {
          const params = () => ({ part: partName(part.part), check: checkName(check) });
          return acceptedOf(part, check)
            ? actions.register({
                id: withdrawId(part.part, check),
                label: () => 'checks.withdraw',
                title: () => 'checks.withdrawTitle',
                params,
                run: () => void withdraw(part.part, check),
              })
            : actions.register({
                id: acceptId(part.part, check),
                label: () => 'checks.accept',
                title: () => 'checks.acceptTitle',
                params,
                run: () => void openAccept(part.part, check),
              });
        }),
    );
    removes.push(
      actions.register({
        id: 'checks.accept.submit',
        label: () => 'checks.acceptSubmit',
        palette: false,
        enabled: () => accepting !== null && !accepting.sending,
        run: () => void accept(),
      }),
      actions.register({
        id: 'checks.accept.cancel',
        label: () => 'form.cancel',
        palette: false,
        run: () => void closeAccept(),
      }),
    );
    return () => removes.forEach((remove) => remove());
  });

  // The word on a whole part that prints with supports (F-900). Its button
  // goes from the part's head to a row of its own and back, so the part takes
  // the focus the clicked one lost.
  $effect.pre(() =>
    registerWithSupports(actions, core, (part) => {
      void tick().then(() => document.activeElement === document.body && sectionOf(part)?.focus());
    }),
  );

  // Each Show button is an action, so the palette lists it (NF-20). It is
  // registered before the list draws the button, which looks it up.
  $effect.pre(() => {
    const removes = core.checks.flatMap((part) =>
      part.results.filter(shows).map((result) => {
        const faces = [...(result.faces ?? [])];
        return actions.register({
          id: showId(part.part, result),
          label: () => 'checks.showFaces',
          title: () => 'checks.showFacesTitle',
          params: () => ({ part: partName(part.part), check: checkName(result.check) }),
          run: () => void showFaces(core, view, part.part, faces),
        });
      }),
    );
    return () => removes.forEach((remove) => remove());
  });

  /** Whether the assembly has rows of its own: in Assemble mode, and elsewhere while something is in the way, the weight is not where it is wanted or a rule of the layout does not hold. */
  const assembly = $derived(
    view.mode === 'assemble'
      ? core.parts.length > 0 || core.layout !== null
      : core.collisions.findings.length + core.collisions.no_room.length + core.onTheWay.findings.length + core.assemblyOrder.findings.length > 0 ||
          core.vehicle.measures.some((one) => one.state === 'known' && one.off_mm !== null) ||
          balanceRows(core).some(({ status }) => status === 'warn') ||
          (core.layout?.rules.some((rule) => rule.miss !== null) ?? false),
  );
</script>

<div class="issues" bind:this={root}>
  {#if assembly}
    <section class="part" aria-label={t('assembly.title')}><AssemblyChecks /></section>
  {/if}
  {#if checks.length === 0}
    {#if !assembly}<p class="empty">{t(core.parts.length === 0 ? 'checks.empty' : 'checks.noneMade')}</p>{/if}
  {:else}
    <TargetChange bind:this={change} />
    {#if refused}
      <div class="refused"><EditResultLine result={refused} /></div>
    {/if}
    {#each checks.slice(0, list.drawn) as part (part.part)}
      {@const nothing = part.results.filter(foundNothing)}
      <section class="part" aria-label={partName(part.part)} data-part={part.part} data-state={part.state} tabindex="-1">
        <div class="head">
          <span class={['badge', partBadge(part)]} aria-hidden="true"></span>
          <span class="name">{partName(part.part)}</span>
          {#if part.made_for && part.error?.code !== 'no_shape'}
            <span class="against">{t('checks.against', { target: madeForLine(part.made_for, t) })}</span>
          {/if}
          {#if part.state === 'checking'}<span class="note" role="status">{t('checks.checking')}</span>{/if}
          <span class="ways">
            {#if improvable(part)}<ActionButton id={`optimize.start.${part.part}`} variant="text" />{/if}
            <!-- What a check finds on a part that is bought is no fault of it: this says so (F-404). -->
            {#if (part.worst === 'warn' || part.worst === 'fail') && actions.has(`part.buy.${part.part}`)}<ActionButton id={`part.buy.${part.part}`} variant="text">{t('part.buyIt')}</ActionButton>{/if}
            {#if !part.with_supports && actions.has(withSupportsId(part.part))}<ActionButton id={withSupportsId(part.part)} variant="text" />{/if}
          </span>
        </div>
        {#if part.error}
          <p class="error">{checksError(part.error)}</p>
          {#if checksBroke(part.error)}<div class="broke"><ReportLink /></div>{/if}
        {/if}
        {#if wholeOf(core.parts, part.part) === part.part}<div class="split"><SplitAnswer part={part.part} /></div>{/if}
        {#if part.results.length > 0 || part.not_checked.length > 0 || part.fits || part.waiting_corrections.length > 0 || part.components.length > 0 || showsOrientation(part)}
          <ul>
            <PartOrientation checks={part} bind:open={compared[part.part]} />
            {#if part.with_supports}
              <li data-check="with_supports" data-status="note" tabindex="-1">
                <span class="badge none" aria-hidden="true"></span>
                <span class="label">{t('checks.withSupports.label')}</span>
                <span class="detail">{t('checks.withSupports.said')} {supportSettings(core.slicer)}</span>
                {#if actions.has(withSupportsId(part.part))}<ActionButton id={withSupportsId(part.part)} variant="text" />{/if}
                <span class="status">{t('checks.status.accepted')}</span>
              </li>
            {/if}
            {#each part.results.filter((result) => !foundNothing(result)) as result (result.check)}
              {@const accepted = acceptedOf(part, result.check)}
              {@const answering = accepting?.part === part.part && accepting.check === result.check ? accepting : null}
              {@const refusal = keptFor(part.part, result.check)}
              <li data-check={result.check} data-status={accepted ? 'accepted' : result.status} tabindex="-1">
                <span class={['badge', accepted ? 'note' : result.status]} aria-hidden="true"></span>
                <span class="label">{resultLabel(result)}</span>
                <span class="detail">
                  {resultDetail(result)}
                  {#if accepted}<span class="accepted">{acceptedLine(accepted)}</span>{/if}
                </span>
                <ActionButton id={whyId(part.part, result.check)} variant="text" />
                {#if shows(result)}<ActionButton id={showId(part.part, result)} variant="text" />{/if}
                {#if isTooBig(result)}{#each splitIds(part.part) as id (id)}<ActionButton {id} variant="text" />{/each}{/if}
                {#if fixes(part, result) && !answering}<ActionButton id={fixId(part.part, result.check)} variant="text" />{/if}
                {#if accepted && !accepted.whole_part}
                  <ActionButton id={withdrawId(part.part, result.check)} variant="text" />
                {:else if result.status === 'warn' && !accepted && !answering}
                  <ActionButton id={acceptId(part.part, result.check)} variant="text" />
                {/if}
                <span class="status">{accepted ? t(accepted.whole_part ? 'checks.status.supports' : 'checks.status.accepted') : statusName(result.status)}</span>
                {#if refusal}<div class="below"><EditResultLine result={refusal} /></div>{/if}
                {#if answering && result.status === 'warn' && !accepted}<div class="below"><AcceptForm form={answering} /></div>{/if}
                {#if asked[whyId(part.part, result.check)]}
                  <WhyAnswer
                    id={whyId(part.part, result.check)}
                    question={{ part: part.part, check: result.check }}
                    what={checkName(result.check)}
                    onclose={() => endWhy(whyId(part.part, result.check))}
                  />
                {/if}
              </li>
            {/each}
            {#if nothing.length > 0}
              <li data-check="nothing" data-status="pass" tabindex="-1">
                <span class="badge pass" aria-hidden="true"></span>
                <span class="label">{t('checks.nothing')}</span>
                <span class="detail">{t('checks.detail.nothing', { checks: nothing.map((r) => checkName(r.check)).join(', ') })}</span>
                <span class="status">{statusName('pass')}</span>
              </li>
            {/if}
            {#each part.not_checked as skipped (skipped.check)}
              <li data-check={skipped.check} data-status="not_checked" tabindex="-1">
                <span class="badge none" aria-hidden="true"></span>
                <span class="label">{checkName(skipped.check)}</span>
                <span class="detail">{notCheckedDetail(skipped.reason)}</span>
                <span class="status">{t('checks.status.notChecked')}</span>
              </li>
            {/each}
            {#if part.fits}
              {@const step = fitsStep(part.fits, part.made_for)}
              {@const waits = openCalibrationOf(part.fits)}
              <li data-check="fits" data-status="note" tabindex="-1">
                <span class="badge none" aria-hidden="true"></span>
                <span class="label">{fitsLabel(part.fits)}</span>
                <span class="detail">{fitsDetail(part.fits, core.parts.find((p) => p.id === part.part), part.made_for)}</span>
                {#if step === 'apply'}
                  <ActionButton id={applyId(part.fits)} variant="text" />
                {:else if step === 'rest' && waits}
                  <ActionButton id={restId(waits)} variant="text" />
                {:else if step === 'coupon'}
                  <ActionButton id="fits.coupon" variant="text" />
                {/if}
                <span class="status">{t('fits.status')}</span>
              </li>
            {/if}
            {#each part.waiting_corrections as waiting (waiting.feature)}
              <li data-check="correction" data-status="note" tabindex="-1">
                <span class="badge none" aria-hidden="true"></span>
                <span class="label">{t('fits.label.waiting')}</span>
                <span class="detail">{waitingDetail(part.part, waiting)}</span>
                <span class="status">{t('fits.status')}</span>
              </li>
            {/each}
            {#each part.components as note (note.component)}
              <!-- F-414: a mount can only be as right as the sizes it was made from. -->
              <li data-check="component" data-component={note.component} data-status="note" tabindex="-1">
                <span class="badge none" aria-hidden="true"></span>
                <span class="label">{note.name}</span>
                <span class="detail">
                  {unmeasuredText(note.unmeasured)}
                  {#if note.newer}{t('component.newer')}{/if}
                </span>
                {#if note.newer}
                  <ActionButton id={takeId(note)} variant="text" />
                {:else}
                  <ActionButton id={openId(note)} variant="text" />
                {/if}
                <span class="status">{t('fits.status')}</span>
              </li>
            {/each}
          </ul>
        {/if}
      </section>
    {/each}
  {/if}
</div>

<style>
  .empty {
    color: var(--muted);
    margin: 10px 0;
  }
  .refused {
    padding: 6px 8px 6px 28px;
    font-size: 12px;
    color: var(--muted);
    border-bottom: 1px solid var(--divider);
    overflow-wrap: anywhere;
  }
  .part + .part {
    border-top: 1px solid var(--divider);
  }
  .part:focus,
  .part :global(li:focus) {
    outline: none;
  }
  .part:focus-visible,
  .part :global(li:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 10px;
    min-height: 30px;
    padding: 2px 8px 0;
  }
  /* What can be done for the part goes to the next line as one, under its name. */
  .ways {
    display: flex;
    flex-wrap: wrap;
    gap: 2px 10px;
    margin-left: 10px;
  }
  .name {
    font-weight: 600;
  }
  .against,
  .note {
    font-size: 12px;
    color: var(--muted);
  }
  .error {
    margin: 0;
    padding: 0 8px 6px 25px;
    color: var(--muted);
  }
  .split {
    padding: 0 8px 0 25px;
  }
  .broke {
    padding: 0 8px 6px 25px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0 0 4px;
  }
  /*
   * One row per check, as the mockup draws it: badge, label, detail, Show,
   * status. PartOrientation draws its row the same way.
   */
  .part :global(li) {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 12px;
    min-height: 34px;
    padding: 2px 8px;
  }
  .part :global(.badge) {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex: none;
    box-sizing: border-box;
  }
  .part :global(.badge.pass) {
    background: var(--ok);
  }
  .part :global(.badge.warn) {
    background: var(--warn);
  }
  .part :global(.badge.fail) {
    background: var(--bad);
  }
  .part :global(.badge.note),
  .part :global(.badge.none) {
    border: 1.5px solid var(--muted);
  }
  .part :global(.label) {
    width: 170px;
    font-weight: 500;
  }
  /* Narrow enough that three buttons in German still leave the status its place. */
  .part :global(.detail) {
    flex: 1 1 200px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .part :global(li .tb:not(.btn)),
  .head :global(.tb) {
    padding: 4px 8px;
    color: var(--accent);
    font-weight: 500;
  }
  .accepted {
    display: block;
    color: var(--text);
  }
  /* The form and a refusal stand below the row's line, under its label. */
  .below {
    flex-basis: 100%;
    padding: 2px 0 6px 20px;
    font-size: 12px;
    color: var(--muted);
  }
  .part :global(.status) {
    width: 72px;
    text-align: right;
    font-size: 12px;
    color: var(--muted);
  }
</style>
