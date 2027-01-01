<script lang="ts">
  // A plan card (F-204): the assistant's plan, its steps and the checks
  // that say when it is done. While the newest plan waits, the user edits
  // its steps and limits or removes a check, then approves it, and the
  // assistant builds it. The key sizes become parameters with sliders
  // (F-102); the edit can take one out, and the size is then a plain number.
  // What is bought and built around stands with its place and the space it
  // has to fit in (F-404, F-407).
  // A plan beyond the user's limits per request says what its build may use
  // instead (F-209).
  // After the build the core measures each check, so the marks are the
  // app's, never the assistant's (AD-18). A build that waits for the user's
  // decision shows its preview and its pictures (F-206), with Accept and
  // Reject, which the assistant panel registers, since the composer offers
  // them too (F-205). One that stopped before its end waits as well: the card
  // says why, and offers to let it go on (F-209). A plan that waits says whether the assistant builds it
  // in one go or alone in stages, and why; the user may choose the other way
  // and sets what a run may take. The card of the run shows how its stages
  // stand (F-215, `RunCard`). Where the assistant says that a check was wrong and
  // not the part, the card shows the old check, the new one, the app's
  // number for each and the reason; only the user's yes corrects it.
  // The assistant wrote the plan: it shows as text, never as HTML (F-810).
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { shown as written } from '../lib/assembly';
  import { componentTitle } from '../lib/component-text';
  import { withoutSize } from '../lib/plan-size';
  import type {
    ChatCorrection,
    ChatPlan,
    InputValue,
    PlanAssertion,
    PlanCheck,
    PlanComponent,
    PlanInput,
    PlanParameter,
    PlanPick,
    PlanSpace,
  } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { count, limitNote } from '../lib/costs';
  import { t, type MessageKey } from '../lib/i18n/index.svelte';
  import { featureName, fullName, partName, partNames } from '../lib/names.svelte';
  import { layoutDraft, layoutWithout, withLayout, type LayoutDraft, type Standing } from '../lib/plan-layout';
  import { answers } from '../lib/programs';
  import { limitsHold, modelGap, runOf, tally } from '../lib/runs';
  import ActionButton from './ActionButton.svelte';
  import BuildPictures from './BuildPictures.svelte';
  import Icon from './Icon.svelte';
  import ModeButtons from './ModeButtons.svelte';
  import PlanLayout from './PlanLayout.svelte';
  import PlanTrial from './PlanTrial.svelte';
  import PreviewList from './PreviewList.svelte';

  let { plan, onstart }: { plan: ChatPlan; onstart?: () => void } = $props();

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');

  const chat = $derived(core.chat);
  /** The newest plan, while it waits for approval: the only card the user can edit and approve. */
  const approvable = $derived(
    plan.state === 'proposed' && chat.waiting === 'approval' && chat.plans.at(-1)?.reply === plan.reply,
  );
  /** The build waits for the user's Accept or Reject. */
  const reviewing = $derived(plan.state === 'review' && chat.waiting === 'review');
  /** Why the build stopped before its end, while what it made waits for the user (F-209). */
  const paused = $derived(plan.state === 'review' ? plan.pause : null);
  /** It stopped at once, so the app has not measured what needs the kernel (NF-05). */
  const unmeasured = $derived(paused === 'stopped' || plan.limit?.limit === 'time');
  /** It went in circles, so the assistant has to take another way first. */
  const circled = $derived(plan.limit?.limit === 'repeated' || plan.limit?.limit === 'stalled');
  /** The user can say yes to a corrected check: also in a stage of a run that waits. */
  const correcting = $derived(plan.state === 'review' && (chat.waiting === 'review' || chat.waiting === 'run'));
  /** The stage of a run whose plan it is: the app approved it, within what the user did (F-215). */
  const ofStage = $derived(chat.messages.find((message) => message.id === plan.reply)?.stage ?? null);

  let editing = $state(false);
  /** The user's version of the plan while they edit it. */
  let draft = $state<PlanInput | null>(null);
  /** Where that version puts the components, and the rooms for them, as typed (F-404, F-407). */
  let layout = $state<LayoutDraft>({ components: [], spaces: [] });
  /** What the core found to speak against those places. */
  let standing = $state<Standing>('sound');
  let busy = $state(false);

  const shown = $derived<PlanInput>(editing && draft ? draft : (plan.approved ?? plan.proposed));
  const edited = $derived(plan.approved !== null && JSON.stringify(plan.approved) !== JSON.stringify(plan.proposed));
  /** Of a plan built in stages, the run has the measure of the whole. */
  const verdict = $derived(plan.verdict ?? runOf(chat, plan)?.verdict ?? null);
  const checks = $derived(verdict?.checks ?? []);
  /** The checks as they count: with the corrections the user said yes to. */
  const asserted = $derived(shown.assertions.map((a) => plan.corrections.find((c) => c.accepted && c.planned.id === a.id)?.corrected ?? a));

  /** The way the user chose on this card, in place of the one it proposes (F-215). */
  let way = $state<PlanPick['mode'] | null>(null);
  const alone = $derived((way ?? plan.picks?.mode) === 'agent' && chat.can_run);
  /** A run needs a plan of several stages: without, the assistant is asked for one first. */
  const staged = $derived((plan.picks?.stages ?? 0) > 1);
  // What the card offers, until the user types something else: another change of the conversation leaves it.
  const offered = $derived(plan.picks?.limits);
  const offeredMinutes = $derived(offered?.minutes);
  const offeredCost = $derived(offered?.cost_usd);
  let minutes = $derived<number | null | undefined>(offeredMinutes);
  let dollars = $derived<number | null | undefined>(offeredCost);
  const allowed = $derived(limitsHold({ minutes, cost_usd: dollars }));

  /** Why this way, in one line. */
  const whyThis = $derived.by((): MessageKey | null => {
    const { picks } = plan;
    if (!picks) return null;
    if (way !== null && way !== picks.mode) return 'plan.way.changed';
    return picks.why === 'model' ? null : `plan.way.${picks.why}`;
  });

  // A card that no longer waits leaves its edit.
  $effect.pre(() => {
    if (!approvable) {
      editing = false;
      draft = null;
    }
  });

  /** Why an edit cannot be approved, by what speaks against its places. */
  const WHY_NOT = { sound: null, empty: 'plan.whyEmpty', refused: 'plan.whyRefused', misfit: 'plan.whyNotTogether' } as const;

  /** The plan as the user edited it, with blank limits left out. */
  function cleaned(input: PlanInput): PlanInput {
    const plain = $state.snapshot(input) as PlanInput;
    const summary = plain.summary?.trim();
    return {
      ...(summary ? { summary } : {}),
      ...(plain.parameters?.length ? { parameters: plain.parameters } : {}),
      ...(plain.components?.length ? { components: plain.components } : {}),
      ...(plain.spaces?.length ? { spaces: plain.spaces } : {}),
      steps: plain.steps.map((step) => step.trim()),
      // The card does not show the tools; the build has them at hand (F-307).
      ...(plain.tools ? { tools: plain.tools } : {}),
      ...(plain.call_count ? { call_count: plain.call_count } : {}),
      ...(plain.stages ? { stages: plain.stages } : {}),
      assertions: plain.assertions.map((a) => {
        const kept: PlanAssertion = { ...a };
        for (const key of ['min_mm', 'max_mm'] as const) {
          const value = kept[key];
          if (typeof value !== 'number' || !Number.isFinite(value)) delete kept[key];
        }
        return kept;
      }),
    };
  }

  /** Whether the edit keeps `submit_plan`'s rules the card can break; the core checks them all. */
  function keepsRules(input: PlanInput): boolean {
    // A plan that only sets sizes has its sizes checked (F-215).
    const proves = input.assertions.length > 0 || (input.parameters?.length ?? 0) > 0;
    return input.steps.length > 0 && input.steps.every((s) => s.trim().length >= 3) && proves;
  }

  /** Builds the plan the way the card shows (F-215). */
  function begin(version: PlanInput | null): Promise<boolean> {
    if (!alone) return core.approvePlan(plan.reply, version);
    if (!staged) return core.askForStages(plan.reply);
    return core.startRun(plan.reply, version, { minutes: minutes ?? 0, cost_usd: dollars ?? 0 });
  }

  /** Why the plan cannot be approved as it stands. */
  function whyNot(): MessageKey | null {
    if (editing && alone && !staged) return 'plan.whyStages';
    if (editing && WHY_NOT[standing]) return WHY_NOT[standing];
    return alone && staged && !allowed ? 'plan.whyLimits' : null;
  }

  async function approve(): Promise<void> {
    busy = true;
    try {
      const version = editing && draft ? cleaned(withLayout(draft, layout)) : null;
      if (await begin(version)) {
        editing = false;
        draft = null;
        onstart?.();
      }
    } finally {
      busy = false;
    }
  }

  $effect.pre(() => {
    if (!approvable) return;
    const removes = [
      actions.register({
        id: 'chat.approve',
        label: () => (!alone ? 'chat.approve' : staged ? 'chat.approveRun' : 'chat.askStages'),
        title: () => (!alone ? 'chat.approveTitle' : staged ? 'chat.approveRunTitle' : 'chat.askStagesTitle'),
        enabled: () =>
          approvable &&
          !busy &&
          chat.turn === null &&
          answers(chat) &&
          core.previewed === null &&
          whyNot() === null &&
          (!editing || (draft !== null && keepsRules(draft) && standing === 'sound')),
        why: whyNot,
        run: () => void approve(),
      }),
      ...(['assistant', 'agent'] as const).map((mode) =>
        actions.register({
          id: `chat.way.${mode}`,
          label: () => `plan.way.${mode}`,
          pressed: () => alone === (mode === 'agent'),
          enabled: () => mode === 'assistant' || chat.can_run,
          why: () => (mode === 'agent' ? modelGap(chat) : null),
          run: () => (way = mode),
        }),
      ),
      actions.register({
        id: 'chat.editPlan',
        label: () => 'chat.editPlan',
        title: () => 'chat.editPlanTitle',
        enabled: () => approvable && !editing,
        run: () => {
          // A card that came back after its approval keeps the user's edits (F-307).
          draft = structuredClone($state.snapshot(plan.approved ?? plan.proposed));
          layout = layoutDraft(draft);
          standing = 'sound';
          editing = true;
        },
      }),
      actions.register({
        id: 'chat.discardEdit',
        label: () => 'chat.discardEdit',
        title: () => 'chat.discardEditTitle',
        enabled: () => editing,
        run: () => {
          editing = false;
          draft = null;
        },
      }),
      actions.register({
        id: 'chat.addStep',
        label: () => 'chat.addStep',
        enabled: () => editing,
        run: () => draft?.steps.push(''),
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  // Each step, size and check of the edit has its own action to take it out
  // (NF-20). A plan keeps at least one step and one check.
  $effect.pre(() => {
    if (!editing || !draft) return;
    const steps = draft.steps.length;
    const asserted = draft.assertions;
    const removes = [
      ...(draft.parameters ?? []).map((p, i) =>
        actions.register({
          id: `chat.removeSize.${i}`,
          label: () => 'chat.removeSize',
          title: () => 'chat.removeSizeTitle',
          params: () => ({ name: p.name }),
          run: () => {
            if (!draft) return;
            layout = layoutWithout($state.snapshot(layout), p.name, p.value);
            draft = withoutSize($state.snapshot(draft) as PlanInput, p.name);
          },
        }),
      ),
      ...Array.from({ length: steps }, (_, i) =>
        actions.register({
          id: `chat.removeStep.${i}`,
          label: () => 'chat.removeStep',
          params: () => ({ n: String(i + 1) }),
          enabled: () => (draft?.steps.length ?? 0) > 1,
          run: () => draft?.steps.splice(i, 1),
        }),
      ),
      ...asserted.map((a, i) =>
        actions.register({
          id: `chat.removeCheck.${i}`,
          label: () => 'chat.removeCheck',
          params: () => ({ id: a.id }),
          enabled: () => (draft?.assertions.length ?? 0) > 1,
          run: () => draft?.assertions.splice(i, 1),
        }),
      ),
    ];
    return () => removes.forEach((remove) => remove());
  });

  // Each correction has its button while the change waits: a yes, and the
  // way back from it. The palette leaves them out: a yes is given where both
  // checks and both numbers are in sight (AD-18).
  $effect.pre(() => {
    if (!correcting) return;
    const removes = plan.corrections.map(({ planned, corrected }, i) => {
      const id = planned.id;
      const yes = () => plan.corrections[i]?.accepted === true;
      return actions.register({
        id: correctId(i),
        label: () => (yes() ? 'chat.correctCheckBack' : 'chat.correctCheck'),
        title: () => (yes() ? 'chat.correctCheckBackTitle' : 'chat.correctCheckTitle'),
        params: () => ({ was: describe(planned), now: describe(corrected) }),
        palette: false,
        enabled: () => !busy,
        run: () => void correct(id, !yes()),
      });
    });
    return () => removes.forEach((remove) => remove());
  });

  /** The action of the correction at `i`. Several stages of a run can wait at once, each with its own. */
  const correctId = (i: number) => (ofStage === null ? `chat.correctCheck.${i}` : `chat.correctCheck.${plan.reply}.${i}`);

  async function correct(id: string, yes: boolean): Promise<void> {
    busy = true;
    try {
      await core.correctCheck(plan.reply, id, yes);
    } finally {
      busy = false;
    }
  }

  function mm(value: number | undefined): string {
    return value === undefined ? '' : String(value);
  }

  /** What the app found for one side of a correction: its number, or why there is none. */
  function found({ measured_mm, detail }: PlanCheck): string {
    if (measured_mm === null) return detail ?? '';
    return t('plan.correction.measured', { value: String(Number(measured_mm.toFixed(3))) });
  }

  function range(a: PlanAssertion): string {
    const min = typeof a.min_mm === 'number' ? a.min_mm : undefined;
    const max = typeof a.max_mm === 'number' ? a.max_mm : undefined;
    if (min !== undefined && max !== undefined) return t('plan.between', { min: mm(min), max: mm(max) });
    if (min !== undefined) return t('plan.atLeast', { min: mm(min) });
    if (max !== undefined) return t('plan.atMost', { max: mm(max) });
    return '';
  }

  /** What an assertion asks for, in words. */
  function describe(a: PlanAssertion): string {
    const part = partName(a.part ?? '');
    const feature = featureName(a.part ?? '', a.feature ?? '');
    switch (a.kind) {
      case 'size':
        return t('plan.size', { part, axis: a.axis ?? '', range: range(a) });
      case 'hole': {
        const head = a.point
          ? t('plan.holeAt', { part, point: a.point, feature })
          : t('plan.hole', { part, feature });
        const more = [
          a.hole_kind ? t('plan.holeKind', { kind: a.hole_kind }) : '',
          a.size ? t('plan.holeSize', { size: a.size }) : '',
          range(a) ? t('plan.diameter', { range: range(a) }) : '',
        ].filter((s) => s !== '');
        return [head, ...more].join(', ');
      }
      case 'clearance':
        return t('plan.clearance', { part, ref: a.ref ?? '', to: target(a), range: range(a) });
      case 'axis_distance':
        return t('plan.axisDistance', { part, ref: a.ref ?? '', to: target(a), range: range(a) });
      case 'position': {
        // F-111: a part that stands in several places is told apart by the place's name.
        const at = a.place && a.place !== a.part ? t('plan.partAt', { part, place: a.place }) : part;
        return t('plan.position', { part: at, axis: a.axis ?? '', range: range(a) });
      }
      case 'checks_pass':
        return t('plan.checksPass', { part });
      case 'fits_target':
        return a.material ? t('plan.fitsTargetIn', { part, material: materialName(a.material) }) : t('plan.fitsTarget', { part });
      case 'no_collisions': {
        const free = a.part ? t('plan.noCollisionsOf', { part }) : t('plan.noCollisions');
        return a.min_mm ? t('plan.apart', { free, min: mm(a.min_mm) }) : free;
      }
      case 'can_be_assembled':
        return a.part ? t('plan.canBeAssembledOf', { part }) : t('plan.canBeAssembled');
      case 'moves_freely': {
        const free = a.part ? t('plan.movesFreelyOf', { part }) : t('plan.movesFreely');
        return a.min_mm ? t('plan.apart', { free, min: mm(a.min_mm) }) : free;
      }
    }
  }

  /** What the library calls a material that the plan names by its id. */
  function materialName(id: string): string {
    const known = core.materials.materials.find((m) => m.id === id.toLowerCase());
    return known?.values?.name ?? id;
  }

  /** The face a distance goes to, with its part when that is another one. */
  function target({ to = '', to_part }: PlanAssertion): string {
    return to_part ? t('plan.faceOf', { face: to, part: partName(to_part) }) : to;
  }

  /** Whether the card can edit the assertion's limits. */
  function bounded(a: PlanAssertion): boolean {
    // AD-04: the rules engine sizes every hole but a plain one.
    if (a.kind === 'hole') return a.hole_kind === 'plain';
    return ['size', 'clearance', 'axis_distance', 'position'].includes(a.kind);
  }

  type Mark = PlanCheck['status'] | 'waiting';

  /**
   * The check of the assertion at `index`. A verdict of the whole plan has
   * one check per assertion, in order, and then the core's own, so it goes by
   * place; any other goes by id, and an assertion it did not measure waits.
   */
  function markOf(a: PlanAssertion, index: number): { mark: Mark; check: PlanCheck | undefined } {
    // No assertion's id has a dot, and each of the core's own has one.
    const whole = checks.filter((c) => !c.id.includes('.')).length === shown.assertions.length;
    return marked(whole ? checks[index] : checks.find((c) => c.id === a.id));
  }

  /** What Verify's checks of the key sizes are named with. */
  const SIZE = 'parameters.';
  const sizeMark = ({ name }: PlanParameter) => marked(checks.find((c) => c.id === `${SIZE}${name}`));
  /** Sizes an earlier stage of the run set and this one is the first to use (F-215). */
  const earlier = $derived(
    checks.filter((c) => c.id.startsWith(SIZE) && !shown.parameters?.some(({ name }) => c.id === `${SIZE}${name}`)),
  );

  /** The core's id for a component of the plan at its place, and for a space of it. */
  const placedMark = ({ part }: PlanComponent) => marked(checks.find((c) => c.id === `layout.${part}`));
  const spaceMark = ({ name }: PlanSpace) => marked(checks.find((c) => c.id === `spaces.${name}`));

  const numbers = (values: InputValue[]) => values.map(written).join(' / ');

  /** What the plan builds around: the part's name, and which component of the library it is. */
  function bought({ part, component }: PlanComponent): string {
    const spec = core.components.components.find((c) => c.id === component)?.spec;
    return t('plan.bought', { part: partName(part), component: spec ? componentTitle(spec) : component });
  }

  /** Where the plan puts it, how it is turned, how long it is there and what holds it. */
  function stands({ space, at_mm, turn_deg, length_mm, held_by }: PlanComponent): string {
    const at = numbers(at_mm ?? [0, 0, 0]);
    return [
      !space ? t('plan.at', { at }) : at_mm ? t('plan.inSpaceAt', { space, at }) : t('plan.inSpace', { space }),
      turn_deg ? t('plan.turned', { turn: numbers(turn_deg) }) : '',
      length_mm === undefined ? '' : t('plan.long', { length: written(length_mm) }),
      held_by ? t('plan.heldBy', { part: partName(held_by) }) : '',
    ].filter((s) => s !== '').join(', ');
  }

  /**
   * Verify's own checks of the bought components (F-404), named with the
   * part and the feature, or with the place of one that stands by itself.
   */
  const COMPONENT = 'components.';
  const mounted = $derived(checks.filter((c) => c.id.startsWith(COMPONENT)));

  /** Verify's own check of how the parts that the build placed or changed go together with the others (F-112). */
  const together = $derived(checks.find((c) => c.id === 'assembly.collisions'));
  /** Its own check of whether each component fits the space it stands on (F-407). */
  const roomy = $derived(checks.find((c) => c.id === 'assembly.spaces'));
  /** And its own check of whether a key and a straight way still reach everything. */
  const order = $derived(checks.find((c) => c.id === 'assembly.order'));
  /** F-112: a check of the assembly that holds still says which parts it left out. */
  const ofAssembly = ({ kind }: PlanAssertion) => kind === 'no_collisions' || kind === 'can_be_assembled' || kind === 'moves_freely';

  function mountedName(id: string): string {
    const [part = '', feature] = id.slice(COMPONENT.length).split('.');
    return feature === undefined ? partName(part) : fullName(part, feature);
  }

  function marked(check: PlanCheck | undefined): { mark: Mark; check: PlanCheck | undefined } {
    return { mark: check?.status ?? 'waiting', check };
  }

  const GLYPHS: Record<Mark, string> = { passed: '✓', failed: '✗', warned: '!', pending: '…', unchecked: '–', waiting: '○' };
</script>

<!-- One thing the app checks, with its mark, more on it, and what the app found when it does not hold, or `always`. -->
{#snippet checked(what: string, { mark, check }: { mark: Mark; check: PlanCheck | undefined }, always = false, more = '')}
  <li data-status={mark}>
    <span class="mark" title={t(`plan.mark.${mark}`)}>
      <span aria-hidden="true">{GLYPHS[mark]}</span><span class="sr">{t(`plan.mark.${mark}`)}</span>
    </span>
    <span class="what">{what}</span>
    {#if more}<span class="more">{more}</span>{/if}
    {#if check?.detail && (always || (mark !== 'passed' && mark !== 'pending'))}<span class="detail">{check.detail}</span>{/if}
  </li>
{/snippet}

<!-- What the build is made around, where each stands, and the room kept for them (F-404, F-407). -->
{#snippet around()}
  {#if shown.components?.length}
    <h4>{t('plan.components')}</h4>
    <ul class="checks" aria-label={t('plan.components')}>
      {#each shown.components as c (c.part)}{@render checked(bought(c), placedMark(c), false, stands(c))}{/each}
    </ul>
  {/if}
  {#if shown.spaces?.length}
    <h4>{t('plan.spaces')}</h4>
    <ul class="checks" aria-label={t('plan.spaces')}>
      {#each shown.spaces as s (s.name)}
        {@render checked(s.name, spaceMark(s), false, t('plan.fromTo', { from: numbers(s.from_mm), to: numbers(s.to_mm) }))}
      {/each}
    </ul>
  {/if}
  {#if approvable && shown.components?.length}<PlanTrial plan={shown} quiet />{/if}
{/snippet}

<!-- A check that was wrong, beside the one it should have been (F-204, AD-18). -->
{#snippet correction(c: ChatCorrection, i: number)}
  <div class="correction" role="group" aria-label={`${t('plan.correction')}: ${describe(c.planned)}`} data-testid="plan-correction" data-accepted={c.accepted}>
    <p class="wrong">{t('plan.correction')}</p>
    <dl>
      {@render side(t('plan.correction.was'), c.planned, c.was)}
      {@render side(t('plan.correction.now'), c.corrected, c.now)}
      <dt>{t('plan.correction.reason')}</dt>
      <dd>{c.reason}</dd>
    </dl>
    {#if c.accepted || !correcting}
      <p class="note">{t(c.accepted ? 'plan.correction.yes' : 'plan.correction.no')}</p>
    {:else if c === plan.corrections.find((other) => !other.accepted)}
      <!-- Once is enough for all that are open. -->
      <p class="note">{t('plan.correction.hint')}</p>
    {/if}
    {#if correcting}
      <div class="row"><ActionButton id={correctId(i)} variant="text" tone="secondary" /></div>
    {/if}
  </div>
{/snippet}

{#snippet side(name: string, a: PlanAssertion, check: PlanCheck)}
  <dt>{name}</dt>
  <dd data-status={check.status}>
    <span>{describe(a)}</span>
    <span class="found">
      <span class="mark" aria-hidden="true">{GLYPHS[check.status]}</span>
      <span>{t('plan.correction.found', { mark: t(`plan.mark.${check.status}`), found: found(check) })}</span>
    </span>
  </dd>
{/snippet}

<!-- Built in one go or alone in stages, why, and what a run may take (F-215). -->
{#snippet howBuilt()}
  <div class="way" data-testid="plan-build">
    <div class="row">
      <span class="who">{t('plan.way')}</span>
      <ModeButtons
        label={t('plan.way')}
        buttons={[
          { mode: 'assistant', action: 'chat.way.assistant' },
          { mode: 'agent', action: 'chat.way.agent' },
        ]}
      />
    </div>
    {#if whyThis}<p class="note" data-testid="plan-way">{t(whyThis)}</p>{/if}
    {#if alone && staged}
      <h4>{t('plan.stages')}</h4>
      <ol class="steps" aria-label={t('plan.stages')}>
        {#each shown.stages ?? [] as stage (stage.id)}
          <li>
            {stage.builds}{#if stage.parts?.length}<span class="more">{partNames(stage.parts).join(', ')}</span>{/if}
          </li>
        {/each}
      </ol>
      <div class="most">
        <label>
          <span>{t('plan.mostCost')}</span>
          <input type="number" min="0.01" max="1000" step="any" bind:value={dollars} />
        </label>
        <label>
          <span>{t('plan.mostMinutes')}</span>
          <input type="number" min="1" max="1440" step="1" bind:value={minutes} />
        </label>
      </div>
      {#if !chat.priced}<p class="note">{t('plan.noPrice')}</p>{/if}
      <p class="note">{t('plan.aloneHint')}</p>
    {:else if alone}
      <p class="note">{t('plan.stagesFirst')}</p>
    {/if}
  </div>
{/snippet}

<section class="plan card" data-state={plan.state} aria-label={t('plan.card')}>
  <header>
    <span class="title">{t(ofStage === null ? 'plan.title' : 'plan.titleStage')}</span>
    <span class="state">{t(paused ? 'plan.state.paused' : plan.state === 'accepted' && plan.pause ? 'plan.state.kept' : `plan.state.${plan.state}`)}</span>
    <span class="spacer"></span>
    {#if approvable && !editing}<span class="edit"><ActionButton id="chat.editPlan" variant="text" /></span>{/if}
  </header>
  <div class="body">
    {#if editing && draft}
      <label class="field">
        <span>{t('plan.summary')}</span>
        <textarea rows="3" bind:value={draft.summary}></textarea>
      </label>
      <fieldset>
        <legend>{t('plan.steps')}</legend>
        <ol class="edit-steps">
          {#each draft.steps as _, i (i)}
            <li>
              <input type="text" bind:value={draft.steps[i]} aria-label={t('plan.step', { n: String(i + 1) })} />
              <ActionButton id={`chat.removeStep.${i}`}><Icon name="close" size={12} /></ActionButton>
            </li>
          {/each}
        </ol>
        <div class="row"><ActionButton id="chat.addStep" variant="text" /></div>
      </fieldset>
      {#if draft.components?.length || draft.spaces?.length}
        <PlanLayout plan={draft} bind:draft={layout} bind:standing />
      {/if}
      {#if draft.parameters?.length}
        <fieldset>
          <legend>{t('plan.sizes')}</legend>
          <ul class="edit-checks">
            {#each draft.parameters as p, i (p.name)}
              <li>
                <span class="what">{p.name} = {p.value}</span>
                <ActionButton id={`chat.removeSize.${i}`}><Icon name="close" size={12} /></ActionButton>
              </li>
            {/each}
          </ul>
        </fieldset>
      {/if}
      <fieldset hidden={draft.assertions.length === 0}>
        <legend>{t('plan.doneWhen')}</legend>
        <ul class="edit-checks">
          {#each draft.assertions as a, i (i)}
            <li>
              <span class="what">{describe(a)}</span>
              <ActionButton id={`chat.removeCheck.${i}`}><Icon name="close" size={12} /></ActionButton>
              {#if bounded(a)}
                <span class="limits">
                  <input
                    type="number"
                    step="any"
                    bind:value={draft.assertions[i]!.min_mm}
                    placeholder={t('plan.minShort')}
                    aria-label={t('plan.min', { id: a.id })}
                  />
                  <input
                    type="number"
                    step="any"
                    bind:value={draft.assertions[i]!.max_mm}
                    placeholder={t('plan.maxShort')}
                    aria-label={t('plan.max', { id: a.id })}
                  />
                </span>
              {/if}
            </li>
          {/each}
        </ul>
      </fieldset>
    {:else}
      {#if shown.summary}<p class="summary">{shown.summary}</p>{/if}
      <ol class="steps" aria-label={t('plan.steps')}>
        {#each shown.steps as step, i (i)}<li>{step}</li>{/each}
      </ol>
      {@render around()}
      {#if shown.parameters?.length || earlier.length > 0}
        <h4>{t('plan.sizes')}</h4>
        <ul class="checks" aria-label={t('plan.sizes')}>
          <!-- One that waits for a later stage says so. -->
          {#each shown.parameters ?? [] as p (p.name)}{@render checked(`${p.name} = ${p.value}`, sizeMark(p), true)}{/each}
          {#each earlier as c (c.id)}{@render checked(c.id.slice(SIZE.length), marked(c), true, t('plan.sizeBefore'))}{/each}
        </ul>
      {/if}
      <!-- A stage that only sets sizes has nothing else to check (F-215). -->
      {#if asserted.length > 0 || mounted.length > 0 || together || roomy || order}
        <h4>{t('plan.doneWhen')}</h4>
        <ul class="checks" aria-label={t('plan.doneWhen')}>
          {#each asserted as a, i (i)}{@render checked(describe(a), markOf(a, i), ofAssembly(a))}{/each}
          <!-- F-414: a mount that holds still says which sizes nobody has measured. -->
          {#each mounted as c (c.id)}{@render checked(t('plan.component', { component: mountedName(c.id) }), marked(c), true)}{/each}
          {#if together}{@render checked(t('plan.noCollisions'), marked(together), true)}{/if}
          {#if roomy}{@render checked(t('plan.fitsSpaces'), marked(roomy), true)}{/if}
          {#if order}{@render checked(t('plan.canBeAssembled'), marked(order), true)}{/if}
        </ul>
      {/if}
      {#if verdict && plan.rounds > 1}<p class="note">{t('plan.rounds', { rounds: String(plan.rounds) })}</p>{/if}
      {#if edited}<p class="note">{t('plan.edited')}</p>{/if}
    {/if}
  </div>
  {#if verdict && !editing}
    <!-- AD-18: the app's word on the build, a band of its own below the plan. -->
    {@const { held, all, waits } = tally(checks)}
    <p class="verified" data-all-hold={waits ? undefined : held === all}>
      {#if held === all}<Icon name="check" size={12} />{:else}<span class="dot" aria-hidden="true"></span>{/if}
      <span>{t(plan.pause ? 'plan.verifiedPaused' : waits ? 'plan.verifiedWaits' : 'plan.verified', { held: String(held), all: String(all) })}</span>
    </p>
  {/if}
  {#if paused}
    <p class="paused" role="note" data-testid="plan-paused">
      {paused === 'limit' ? (plan.limit ? limitNote(plan.limit, ofStage !== null) : '') : t(`plan.paused.${paused}`)}{#if unmeasured}{` ${t('plan.pausedUnmeasured')}`}{/if}
    </p>
  {/if}
  {#if plan.state !== 'rejected' && !editing}
    {#each plan.corrections as c, i (c.planned.id)}{@render correction(c, i)}{/each}
  {/if}
  {#if approvable && plan.picks && (chat.can_run || chat.mode === 'agent')}
    {@render howBuilt()}
  {/if}
  {#if approvable && plan.raises && !alone}
    <!-- F-209: a plan beyond the limits per request says so before it is approved. -->
    <div class="raises" role="note" data-testid="plan-raises">
      <p>{t('plan.raises', { calls: count(plan.raises.calls) })}</p>
      <ul>
        {#if plan.raises.tool_calls !== null}
          <li>
            {t('plan.raises.toolCalls', {
              allowed: count(plan.raises.tool_calls),
              limit: count(chat.limits.tool_calls),
            })}
          </li>
        {/if}
        {#if plan.raises.tokens !== null}
          <li>
            {t('plan.raises.tokens', { allowed: count(plan.raises.tokens), limit: count(chat.limits.tokens) })}
          </li>
        {/if}
      </ul>
      <p>{t('plan.raises.rest')}</p>
    </div>
  {/if}
  {#if approvable}
    <div class="foot">
      {#if editing}<ActionButton id="chat.discardEdit" variant="text" tone="secondary" />{/if}
      <ActionButton id="chat.approve" variant="text" tone="primary" />
    </div>
  {/if}
  {#if reviewing}
    <PreviewList />
    <BuildPictures {plan} />
    <p class="hint">
      {t(paused ? 'plan.pausedHint' : 'plan.reviewHint')}{#if paused && circled}{` ${t('plan.pausedOtherWay')}`}{/if}
    </p>
    <div class="foot" data-paused={paused !== null}>
      <ActionButton id="chat.reject" variant="text" tone="secondary" />
      <ActionButton id="chat.accept" variant="text" tone={paused ? 'secondary' : 'primary'} />
      {#if paused}<ActionButton id="chat.goOn" variant="text" tone="primary" />{/if}
    </div>
  {/if}
</section>

<style>
  /* A card on the assistant's well: a header band, the plan, the app's
     verdict as a band, and a footer band with the decision (mockups). */
  .plan {
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .plan[data-state='proposed'] {
    border-color: var(--accent);
  }
  /* The change waits for the user: the card stands out with a soft ring. */
  .plan[data-state='review'] {
    border-color: var(--accent);
    box-shadow:
      var(--elev-1),
      0 0 0 3px var(--accent-soft);
  }
  header {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 22px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--divider);
    background: var(--card-head);
  }
  .title {
    font-weight: 600;
  }
  .state {
    font-size: 12px;
    color: var(--muted);
  }
  .state::before {
    content: '·';
    margin-right: 6px;
  }
  .edit :global(.tb) {
    padding: 2px 6px;
    border-radius: 4px;
    font-size: 12px;
    font-weight: 500;
    color: var(--accent);
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 12px;
  }
  .summary {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .steps,
  .edit-steps {
    margin: 0;
    padding-left: 20px;
    display: flex;
    flex-direction: column;
    gap: 2px;
    overflow-wrap: anywhere;
  }
  h4 {
    margin: 4px 0 0;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .checks,
  .edit-checks {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .checks li {
    display: grid;
    grid-template-columns: 16px 1fr;
    column-gap: 4px;
  }
  .checks .more,
  .checks .detail {
    grid-column: 2;
    font-size: 12px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .what {
    overflow-wrap: anywhere;
  }
  .mark {
    text-align: center;
    color: var(--muted);
  }
  [data-status='passed'] .mark {
    color: var(--ok);
  }
  [data-status='failed'] .mark,
  [data-status='failed'] .detail {
    color: var(--bad);
  }
  [data-status='warned'] .mark {
    font-weight: 600;
    color: var(--warn);
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .verified {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
    padding: 8px 12px;
    border-top: 1px solid var(--divider);
    font-size: 12px;
    color: var(--muted);
    background: var(--warn-soft);
  }
  /* All checks hold: a green check on a soft green band. Not all hold: a
     warning dot on a soft warning band, with a warning line above it. */
  .verified[data-all-hold='true'] {
    color: var(--ok);
    background: var(--ok-soft);
  }
  .verified[data-all-hold='false'] {
    border-top-color: var(--warn);
  }
  /* Why the build stopped before its end. */
  .paused {
    margin: 0;
    padding: 8px 12px;
    border-top: 1px solid var(--warn);
    font-size: 12px;
    background: var(--warn-soft);
  }
  /* The rest waits for a later stage, which is no fault. */
  .verified:not([data-all-hold]) {
    background: var(--panel);
  }
  .verified span:not(.dot) {
    color: var(--muted);
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex: none;
    background: var(--warn);
  }
  .verified:not([data-all-hold]) .dot {
    background: var(--muted);
  }
  [data-all-hold='true'] .dot {
    background: var(--ok);
  }
  .way {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 12px 10px;
    border-top: 1px solid var(--divider);
  }
  .way .row {
    flex-wrap: wrap;
    justify-content: space-between;
  }
  .who {
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .steps .more {
    display: block;
    font-size: 12px;
    color: var(--muted);
  }
  .most {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 12px;
  }
  .most label {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 12px;
    color: var(--muted);
  }
  .raises {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 8px 12px;
    border-top: 1px solid var(--warn);
    font-size: 12px;
    background: var(--warn-soft);
  }
  .raises p,
  .raises ul {
    margin: 0;
  }
  .raises ul {
    padding-left: 20px;
  }
  /* A question to the user, so a band that stands out as the limits do. */
  .correction {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 12px 10px;
    border-top: 1px solid var(--warn);
    background: var(--warn-soft);
  }
  .correction[data-accepted='true'] {
    border-top-color: var(--divider);
    background: var(--ok-soft);
  }
  .wrong {
    margin: 0;
    font-weight: 600;
  }
  .correction dl {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 4px 10px;
    margin: 0;
  }
  .correction dt {
    font-size: 12px;
    line-height: 18px;
    color: var(--muted);
  }
  .correction dd {
    display: flex;
    flex-direction: column;
    margin: 0;
    overflow-wrap: anywhere;
  }
  .found {
    display: flex;
    gap: 4px;
    font-size: 12px;
  }
  .note {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
  .hint {
    margin: 0;
    padding: 0 12px 8px;
    font-size: 12px;
    color: var(--muted);
  }
  fieldset {
    margin: 0;
    padding: 0;
    border: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  legend {
    padding: 0;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 12px;
    color: var(--muted);
  }
  .edit-steps li {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .edit-checks li {
    display: grid;
    grid-template-columns: 1fr auto;
    align-items: center;
    gap: 4px;
  }
  .limits {
    grid-column: 1 / -1;
    display: flex;
    gap: 4px;
  }
  input[type='text'],
  input[type='number'],
  textarea {
    font: inherit;
    color: var(--text);
    background: var(--card);
    border: 1px solid var(--input-border);
    border-radius: 6px;
    padding: 2px 6px;
    min-width: 0;
  }
  textarea {
    resize: vertical;
  }
  .edit-steps input[type='text'] {
    flex: 1;
  }
  input[type='number'] {
    width: 80px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .foot {
    display: flex;
    gap: 8px;
    padding: 10px 12px;
    border-top: 1px solid var(--divider);
    background: var(--card-head);
  }
  .foot :global(.btn) {
    flex: 1;
    min-height: 34px;
  }
  /* Three buttons: each as wide as its words need, on one line. */
  .foot[data-paused='true'] :global(.btn) {
    flex: 1 1 auto;
    white-space: nowrap;
  }
  .spacer {
    flex: 1;
  }
</style>
