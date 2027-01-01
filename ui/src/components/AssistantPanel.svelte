<script lang="ts">
  // The assistant panel (spec section 7; F-200, F-309): the conversation the
  // core keeps, the reply as it streams, and the box to write the next
  // message with its images and the current selection. The model menu
  // beside the send button switches the model and where it runs (F-300,
  // F-313). Messages show as text, never as HTML (F-810); a reply's bold
  // text, lists, headings and code show as such (`ReplyText`). The assistant's
  // questions wait in a card under the reply that asked them, each with its
  // proposed answer (F-203). A plan waits in a card under the reply that
  // submitted it; once it is built and checked, its change waits there for
  // the user's Accept or Reject, and the composer is locked (F-204, F-205).
  // A proposed project plan waits in a card of its own, to be edited and
  // accepted (F-901). What it offers to remember for the whole project stands
  // in a small card, and nothing waits for that (F-212).
  // A tool call that needs the user's click waits in a card under its reply,
  // with Allow and Don't allow, and says in plain words what it does
  // (`allow.ts`); Stop still ends the turn (F-209, NF-12). A turn that
  // reached one of its limits says which (F-209).
  // F-302: the panel follows what the model in use can do. Without image
  // input the paperclip is off and a note says the conversation's images
  // stay behind; without tools a note says the model only talks; a reply
  // under way says when its model thinks, and a reply that thinking cut off
  // with no text says so.
  // F-215: the switch above the message box says how plans are built: in one
  // go, alone in stages, or by the plan. The stages of a run stand under a
  // heading each, and its card (`RunCard`) under the last message of it.
  // F-310: a program from outside, such as the user's own Claude Code, can
  // stand where the model does. A strip above the conversation says so, its
  // messages carry its name, and what the user answers goes to it.
  import { getContext, tick, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import { asked, ownNames } from '../lib/allow';
  import type { ChatCall, ChatImage, ChatMessage, ChatRetry, ChatRun } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { broke } from '../lib/failure';
  import { fixText } from '../lib/fixes';
  import { failureMessage, t } from '../lib/i18n/index.svelte';
  import { isTextField } from '../lib/keyboard';
  import { featureName, partName, partNames } from '../lib/names.svelte';
  import { costWarnings, limitNote } from '../lib/costs';
  import { answers as somebodyAnswers } from '../lib/programs';
  import { modelLabel } from '../lib/project-actions';
  import { cardAt, modelGap, openRun, stepLabel, tally } from '../lib/runs';
  import { selectionLabel } from '../lib/selection-label';
  import { turnWait } from '../lib/turn-wait';
  import type { View } from '../lib/view.svelte';
  import ActionButton from './ActionButton.svelte';
  import Icon from './Icon.svelte';
  import ModeButtons from './ModeButtons.svelte';
  import ModelMenu from './ModelMenu.svelte';
  import OfferCard from './OfferCard.svelte';
  import PlanCard from './PlanCard.svelte';
  import ProgramStrip from './ProgramStrip.svelte';
  import ProposalCard from './ProposalCard.svelte';
  import QuestionFields from './QuestionFields.svelte';
  import ReplyText from './ReplyText.svelte';
  import ReportLink from './ReportLink.svelte';
  import RunCard from './RunCard.svelte';
  import Working from './Working.svelte';

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const view = getContext<View>('view');

  let text = $state('');
  let sending = $state(false);
  let box = $state<HTMLTextAreaElement>();
  let panel = $state<HTMLElement>();
  let list = $state<HTMLElement>();
  /** Whether the list follows the reply: until the user scrolls up. */
  let following = true;
  /** Whether the conversation has just opened and the user has done nothing in it yet. */
  let arriving = false;
  /** The answers typed into the questions card, one per question. */
  let answers = $state<string[]>([]);
  let answering = $state(false);

  const chat = $derived(core.chat);
  const warnings = $derived(costWarnings(core));
  const open = $derived(core.project !== null);
  /** A model or a program from outside answers what the user says now. */
  const answered = $derived(somebodyAnswers(chat));
  const replying = $derived(chat.turn !== null);
  const questions = $derived(chat.questions);
  /** The build's change waits for the user's decision: no message until then. */
  const locked = $derived(chat.waiting === 'review');
  /** It is of a build that stopped before its end, so the user can let that go on (F-209). */
  const paused = $derived(locked && chat.plans.at(-1)?.pause != null);
  /** The run that waits for the user: no message until they decide on its stages. */
  const run = $derived(chat.waiting === 'run' ? openRun(chat) : null);
  /** What to do first while something else is in the preview. */
  const LOCKED = { fix: 'fix.locked', optimize: 'optimize.locked', version: 'versions.locked' } as const;
  let deciding = $state(false);
  /** The ways a plan can be built, as the switch has them (F-215). */
  const MODES = ['auto', 'assistant', 'agent'] as const;
  /** A tool call waits for the user's click: no message until then, but Stop ends the turn. */
  const confirming = $derived(chat.waiting === 'confirmation' ? chat.confirming : null);
  /** The turn runs, or waits for a click: Stop ends it (F-209). */
  const stoppable = $derived(replying || confirming !== null);
  /** NF-05: why what the user just sent has not started yet. */
  const waiting = $derived(turnWait(core, t));
  let clicking = $state(false);

  /** The user's click on the call that waits (F-209, NF-12). */
  async function confirm(allow: boolean): Promise<void> {
    clicking = true;
    try {
      if (await core.confirmCall(allow)) toReply();
    } finally {
      clicking = false;
    }
  }

  /** The history label of the build's change: the plan's summary, in short (F-205). */
  function buildLabel(): string {
    const plan = chat.plans.find((p) => p.state === 'review');
    return stepLabel((plan?.approved ?? plan?.proposed)?.summary ?? '', t);
  }

  /** Accepts or rejects the build's change (F-204, F-205). */
  async function decide(accept: boolean): Promise<void> {
    deciding = true;
    try {
      // No reply comes of it, so the card stays where the user clicked it.
      await (accept ? core.acceptBuild(buildLabel()) : core.rejectBuild());
    } finally {
      deciding = false;
    }
  }
  /** Lets the build go on that stopped before its end (F-209). */
  async function goOn(): Promise<void> {
    deciding = true;
    try {
      if (await core.goOn()) toReply();
    } finally {
      deciding = false;
    }
  }
  /** The reply whose questions the card shows. Every chat patch brings a new slice, so the card goes by this. */
  const asking = $derived(questions?.reply ?? null);

  // New questions start with blank answers; what the user typed stays
  // through any other change to the conversation.
  $effect.pre(() => {
    void asking;
    answers = untrack(() => (questions?.items ?? []).map(() => ''));
  });

  /** Sends the card's answers; with `proposals`, every proposed one (F-203). */
  async function answer(proposals: boolean): Promise<void> {
    answering = true;
    try {
      const given = answers.map((a) => (proposals || a.trim() === '' ? null : a));
      if (await core.answerQuestions(given)) toReply();
    } finally {
      answering = false;
    }
  }

  async function send(): Promise<void> {
    const message = text;
    sending = true;
    try {
      if (await core.sendMessage(message)) {
        // A message the user changed while it was sent stays in the box.
        if (text === message) text = '';
        toReply();
      }
    } finally {
      sending = false;
    }
  }

  $effect.pre(() => {
    const removes = [
      actions.register({
        id: 'chat.send',
        label: () => 'chat.send',
        title: () => 'chat.sendTitle',
        enabled: () =>
          open &&
          answered &&
          !replying &&
          !locked &&
          run === null &&
          core.previewed === null &&
          confirming === null &&
          !sending &&
          (text.trim() !== '' || chat.draft.length > 0),
        run: () => void send(),
      }),
      actions.register({
        id: 'chat.answer',
        label: () => 'chat.answer',
        title: () => 'chat.answerTitle',
        enabled: () => questions !== null && answered && !replying && !answering && core.previewed === null,
        run: () => void answer(false),
      }),
      actions.register({
        id: 'chat.answerDefaults',
        label: () => 'chat.answerDefaults',
        title: () => 'chat.answerDefaultsTitle',
        enabled: () => questions !== null && answered && !replying && !answering && core.previewed === null,
        run: () => void answer(true),
      }),
      actions.register({
        id: 'chat.accept',
        label: () => (paused ? 'chat.keep' : 'chat.accept'),
        title: () => (paused ? 'chat.keepTitle' : 'chat.acceptTitle'),
        enabled: () => locked && !deciding,
        run: () => void decide(true),
      }),
      actions.register({
        id: 'chat.reject',
        label: () => 'chat.reject',
        title: () => 'chat.rejectTitle',
        enabled: () => locked && !deciding,
        run: () => void decide(false),
      }),
      // While the turn stops, its wait for a click ends: a click now
      // would find nothing waiting (F-209).
      actions.register({
        id: 'chat.allow',
        label: () => 'chat.allow',
        title: () => 'chat.allowTitle',
        enabled: () => confirming !== null && !clicking && !core.stopping,
        run: () => void confirm(true),
      }),
      actions.register({
        id: 'chat.decline',
        label: () => 'chat.decline',
        title: () => 'chat.declineTitle',
        enabled: () => confirming !== null && !clicking && !core.stopping,
        run: () => void confirm(false),
      }),
      actions.register({
        id: 'chat.stop',
        // NF-05: the click shows at once, also while the core still ends
        // a tool call; a second click sends nothing.
        label: () => (core.stopping ? 'chat.stopping' : 'chat.stop'),
        title: () => (core.stopping ? 'chat.stoppingTitle' : 'chat.stopTitle'),
        enabled: () => stoppable && !core.stopping,
        run: () => void core.stopReply(),
      }),
      ...MODES.map((mode) =>
        actions.register({
          id: `chat.mode.${mode}`,
          label: () => `work.pick.${mode}`,
          pressed: () => chat.mode === mode,
          enabled: () => mode !== 'agent' || chat.can_run,
          why: () => (mode === 'agent' ? modelGap(chat) : null),
          run: () => void core.setWorkMode(mode),
        }),
      ),
      actions.register({
        id: 'chat.attach',
        label: () => 'chat.attach',
        title: () => (chat.abilities.images ? 'chat.attachTitle' : 'chat.attachNoImages'),
        enabled: () => open && chat.model !== null && chat.abilities.images && chat.draft.length < 4,
        run: () => void core.attachImage(t('chat.attachTitle'), t('chat.images')),
      }),
      actions.register({
        id: 'chat.focus',
        label: () => 'chat.focus',
        enabled: () => open && answered,
        run: () => {
          view.showAssistant();
          // After the palette that ran it has closed and given its focus back.
          void tick().then(() => box?.focus());
        },
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  $effect.pre(() => {
    if (!paused) return;
    return actions.register({
      id: 'chat.goOn',
      label: () => 'chat.goOn',
      title: () => 'chat.goOnTitle',
      enabled: () => !deciding && answered,
      run: () => void goOn(),
    });
  });

  // Each attached image has its own action to take it off (NF-20).
  $effect.pre(() => {
    const removes = chat.draft.map((image) =>
      actions.register({
        id: `chat.detach.${image.id}`,
        label: () => 'chat.detach',
        params: () => ({ name: image.name }),
        run: () => void core.detachImage(image.id),
      }),
    );
    return () => removes.forEach((remove) => remove());
  });

  // The first-run guide's request goes into the box for the user to read
  // and send. What the user typed there stays, with the request below it.
  $effect(() => {
    const request = view.request;
    if (request === null) return;
    untrack(() => {
      view.request = null;
      if (!text.includes(request)) text = text.trim() === '' ? request : `${text.trimEnd()}\n\n${request}`;
      void tick().then(() => box?.focus());
    });
  });

  function onkeydown(event: KeyboardEvent): void {
    // Enter sends, Shift+Enter starts a new line; a composing input method
    // keeps its Enter.
    if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      actions.run('chat.send');
    }
  }

  /** Where the list stood when it last scrolled, or was moved up as it got shorter. */
  let stood = 0;
  const atEnd = ({ scrollTop, scrollHeight, clientHeight }: HTMLElement): boolean => scrollHeight - scrollTop - clientHeight < 24;
  function onscroll(): void {
    if (!list) return;
    // Only a way up is the user's: the browser reports the list's own scroll
    // late, and a fast reply has grown past that place by then.
    if (atEnd(list)) following ||= list.scrollTop > stood;
    else if (list.scrollTop < stood) following = false;
    stood = list.scrollTop;
  }

  /**
   * The browser glides up from the end in small steps, and a reply that grows meanwhile would take the list back. So the
   * wheel or the key itself says that the user goes up. One that a box inside the list takes, such as a long input, does not.
   */
  function goesUp(from: EventTarget | null): void {
    if (!list || list.scrollTop <= 0) return;
    for (let at = from instanceof Element ? from : null; at && at !== list; at = at.parentElement) {
      if (at.scrollTop > 0) return;
    }
    following = false;
  }

  /** A swipe to the side on a touchpad goes a little up as well. */
  function onwheel(event: WheelEvent): void {
    if (event.deltaY < 0 && !event.ctrlKey && Math.abs(event.deltaY) > Math.abs(event.deltaX)) goesUp(event.target);
  }

  // A card that goes, or a note above the message box, makes the list shorter
  // or its room larger, and the browser moves a list at its end up. That way
  // up is not the user's, but its report comes late too. So it is read here,
  // before the next reply grows. A growing reply costs that layout only where
  // its caret goes on to a new paragraph, about half a millisecond (NF-05).
  $effect(() => {
    if (!panel) return;
    const watch = new MutationObserver((changes) => {
      if (list && following && changes.some((change) => change.removedNodes.length > 0) && atEnd(list)) stood = list.scrollTop;
      if (arriving) toEnd();
    });
    watch.observe(panel, { childList: true, subtree: true });
    return () => watch.disconnect();
  });

  // NF-05: at most once a frame. Reading the list's height lays the whole
  // conversation out, and a fast model sends many pieces in one frame.
  let follow = 0;
  function toEnd(): void {
    if (follow !== 0) return;
    follow = requestAnimationFrame(() => {
      follow = 0;
      // The user may have scrolled up since.
      if (!list || !following) return;
      list.scrollTo({ top: list.scrollHeight });
      stood = list.scrollTop;
    });
  }

  /** What the user just sent, or a click, starts a reply: the list shows it, wherever it was scrolled to. */
  function toReply(): void {
    following = true;
    toEnd();
  }

  // Another conversation shows its end. It is known by its first message: the
  // list of conversations changes with each step of the open one, and names it
  // anew when its file had to be written anew. After a restart the card of a
  // run that waits still grows: the core works out what its stages change once
  // the project is open (F-215). The end stays in sight until the user does
  // something here.
  const conversation = $derived(chat.messages[0]?.id);
  $effect(() => {
    void conversation;
    arriving = true;
    toReply();
  });
  const acted = (): void => {
    arriving = false;
  };
  function onkey(event: KeyboardEvent): void {
    acted();
    if (['ArrowUp', 'PageUp', 'Home'].includes(event.key) && list?.contains(event.target as Node) && !isTextField(event.target)) goesUp(event.target);
  }

  // The list follows the turn under way, unless the user scrolled up: each
  // reply as it grows, its tools, and the card the turn ends with. Without a
  // turn nothing moves it: the user reads there, or clicked something in a
  // card, such as the yes to a corrected check, and wants to see that card.
  const count = $derived(chat.messages.length);
  $effect(() => {
    void count;
    if (replying) {
      arriving = false;
      void core.chat;
      void core.streamed?.text;
    }
    if (following) toEnd();
  });
  $effect(() => () => cancelAnimationFrame(follow));

  function size(image: ChatImage): string {
    const kb = image.bytes / 1024;
    return kb < 1024 ? t('chat.sizeKb', { size: Math.max(1, Math.round(kb)).toString() }) : t('chat.sizeMb', { size: (kb / 1024).toFixed(1) });
  }

  /** Whether the conversation or the next message holds an image the model in use cannot read (F-302). */
  const imagesLeftOut = $derived(
    chat.model !== null && !chat.abilities.images && (chat.draft.length > 0 || chat.messages.some((m) => m.images.some((image) => image.kept))),
  );

  /** How a reply ended, when not as it should, and what became of the build it ended. */
  function ending(message: ChatMessage): string | null {
    const plan = chat.plans.find((plan) => plan.ended === message.id);
    const became = plan?.state === 'stopped' ? 'lost' : plan?.state === 'review' && plan.pause !== null ? 'paused' : null;
    // A build that kept something goes on or is decided on: no new request is due.
    const wentOn = chat.messages[chat.messages.findIndex((m) => m.id === message.id) + 1]?.goes_on != null;
    const lost = !plan || plan.state === 'stopped';
    const advised = message.limit?.limit === 'repeated' && message.stage === null && lost && !wentOn;
    const said = [reason(message), advised && t('chat.limit.repeatedAdvice'), became && t(`chat.${became}.${message.stage === null ? 'build' : 'stage'}`)];
    return said.filter(Boolean).join(' ') || null;
  }

  function reason(message: ChatMessage): string | null {
    if (message.state === 'stopped') return t('chat.stopped');
    // D-11: the project closed in the middle of it.
    if (message.state === 'interrupted') return t('chat.interrupted');
    // F-302: a thinking model can spend the whole limit before it writes.
    if (message.state === 'cut_off' && message.thought && message.text.trim() === '') {
      return chat.abilities.thinking ? t('chat.cutOffThinking') : `${t('chat.cutOffThinking')} ${t('chat.cutOffThinkingHint')}`;
    }
    if (message.state === 'cut_off') return t('chat.cutOff');
    if (message.state === 'limit' && message.limit) return limitNote(message.limit, message.stage !== null);
    if (message.state === 'retried' && message.retry) return retryNote(message, message.retry);
    return null;
  }

  /** Why the app asked for a reply again, and which try that was (F-309). */
  function retryNote(message: ChatMessage, { number, of, wait_s }: ChatRetry): string {
    const code = message.error?.code;
    const tries = { number: number.toString(), of: of.toString() };
    if (code === 'model_bad_call') return t('chat.retried.badCall', tries);
    if (code === 'model_too_long') return t('chat.retried.tooLong', tries);
    // The note stays in the conversation, also when the user stopped the wait.
    const next = chat.messages[chat.messages.findIndex((m) => m.id === message.id) + 1];
    const waits = next?.state === 'streaming' && core.textOf(next) === '';
    return t(waits ? 'chat.retried.busy' : 'chat.retried.wasBusy', { ...tries, seconds: wait_s.toString() });
  }

  /** What the card says of the waiting call. */
  const ask = $derived(
    confirming &&
      asked(confirming, {
        program: chat.program,
        building: chat.plans.at(-1)?.state === 'building',
        slicer: core.slicer.in_use,
        rules: core.layout?.rules ?? [],
        own: ownNames(core.printers, core.materials),
      }),
  );

  /** Where a call failed, from the part to the face or edge it names. */
  function placeOf({ part, feature, reference }: NonNullable<ChatCall['place']>): (string | null | undefined)[] {
    return [part && partName(part), feature && featureName(part ?? '', feature), reference];
  }

  /** The waiting call's input, as text: the model wrote it, so it never shows as HTML (F-810). */
  function inputText(input: unknown): string {
    return JSON.stringify(input, null, 2) ?? '';
  }

  function outcome(call: ChatCall): string {
    if (call.state === 'ok') return t('chat.callOk');
    if (call.state === 'not_run') return t('chat.callNotRun');
    return t('chat.callFailed');
  }

  /** The heading above what the assistant did for a stage: the app's own message that starts it (F-215). */
  function stageHead({ role, stage, goes_on }: ChatMessage): string | null {
    const stages = chat.runs.find((run) => run.plan === stage?.run)?.stages;
    if (role !== 'user' || !stage || !stages) return null;
    return t(goes_on === null ? 'run.stageHead' : 'run.stageAgain', { n: String(stage.stage + 1), all: String(stages.length), builds: stages[stage.stage]?.builds ?? '' });
  }

  /** What the conversation shows: all but the app's own yes to the plan of a stage. */
  const messages = $derived(chat.messages.filter((message) => message.stage === null || message.approval === null));

  type Row = { key: string; message: ChatMessage; i: number; run?: undefined } | { key: string; run: ChatRun };
  /**
   * The rows of the conversation: the messages, and the card of each run. The
   * card is a row of its own, so it stays the same one, with what the user
   * typed or ticked in it, while messages come in above it (F-215).
   */
  const rows = $derived.by((): Row[] => {
    const cards = cardAt(chat);
    return messages.flatMap((message, i): Row[] => {
      const run = cards.get(message.id);
      return [{ key: `${message.id}`, message, i }, ...(run ? [{ key: `run-${run.plan}`, run }] : [])];
    });
  });

  /** The programs from outside that gave this conversation a task (F-310). */
  const programs = $derived(new Set(chat.messages.flatMap((message) => message.by ?? [])));

  /** Whether the reply above names the same program: each call of a program is a reply of its own, so its name would stand above every one. */
  function namedAbove(message: ChatMessage, i: number): boolean {
    const above = messages[i - 1];
    return message.model !== null && programs.has(message.model) && above?.role === 'assistant' && above.model === message.model;
  }
</script>

<div class="chat" bind:this={panel} onpointerdowncapture={acted} onkeydowncapture={onkey}>
  <ProgramStrip />
  <ol class="messages" bind:this={list} {onscroll} {onwheel} aria-label={t('chat.conversation')}>
    {#each rows as row (row.key)}
      {#if row.run}
        <li><RunCard run={row.run} plan={chat.plans.find((p) => p.reply === row.run.plan) ?? null} onstart={toReply} /></li>
      {:else}
        {@const { message, i } = row}
        {@const head = stageHead(message)}
        <li class="message {message.role}" class:stage={head !== null} data-state={message.state}>
          {#if message.role === 'assistant' && message.model !== null}
            <!-- UC-08: the model can change in mid-conversation, so each reply names its own. -->
            <p class="from" class:who={namedAbove(message, i)} title={message.model}>
              <span class="who">{t('chat.fromAssistant')}</span>
              <span class="by" aria-hidden="true"></span>{modelLabel(core.models, message.model)}
            </p>
          {:else if message.role === 'assistant'}
            <p class="from"><span class="by" aria-hidden="true"></span>{t('chat.assistant')}</p>
          {:else if message.by !== null}
            <!-- F-310: a program from outside wrote it, not the user. -->
            <p class="from"><span class="by" aria-hidden="true"></span>{t('chat.fromProgram', { program: message.by })}</p>
          {:else if head !== null}
            <h3 class="head">{head}</h3>
          {:else}
            <span class="who">{t('chat.fromUser')}</span>
          {/if}
          {#if message.selection.length > 0}
            <ul class="chips" aria-label={t('chat.withSelection')}>
              {#each message.selection as selected, i (i)}<li class="chip">{selectionLabel(selected)}</li>{/each}
            </ul>
          {/if}
          {#if message.images.length > 0}
            <ul class="chips" aria-label={t('chat.images')}>
              {#each message.images as image (image.id)}
                <li class="chip" title={image.kept ? undefined : t('chat.imageGoneTitle')}>
                  <Icon name="image" size={12} />{image.name}{#if !image.kept}<span class="gone">{t('chat.imageGone')}</span>{/if}
                </li>
              {/each}
            </ul>
          {/if}
          {#if message.answers.length > 0}
            <dl class="answers" aria-label={t('chat.answers')}>
              {#each message.answers as given, i (i)}
                <dt>{given.question}</dt>
                <dd>
                  {given.answer}{#if given.default}<span class="proposal">{t('chat.tookProposal')}</span>{/if}
                </dd>
              {/each}
            </dl>
          {/if}
          {#if message.approval}
            <p class="text">{t(message.approval.edited ? 'chat.approvedEdited' : 'chat.approved')}</p>
          {/if}
          {#if message.asks_stages}<p class="text">{t('chat.asksStages')}</p>{/if}
          {#if head === null && message.goes_on !== null}<p class="text">{t('chat.goesOn')}</p>{/if}
          {#if head !== null || message.asks_stages || message.goes_on !== null}
            <!-- The app wrote the rest for the model. -->
          {:else if message.role === 'user' && message.text !== ''}
            <!-- What the user typed shows as they typed it. -->
            <p class="text">{message.text}</p>
            {#if message.facts}
              <!-- What went to the model with it, which the user did not type (F-907). -->
              <details class="facts"><summary>{t('chat.facts')}</summary><p>{message.facts}</p></details>
            {/if}
          {:else if message.state === 'streaming' || message.text !== ''}
            {@const streaming = message.state === 'streaming'}
            <div class="text" aria-busy={streaming || undefined}>
              <ReplyText text={core.textOf(message)} open={message.state !== 'done'}>
                {#snippet end()}
                  {#if streaming}{#if core.thinkingOf(message)}<span class="thinking">{t('chat.thinking')}</span>{/if}<span class="caret" aria-hidden="true"></span>{/if}
                {/snippet}
              </ReplyText>
            </div>
          {/if}
          {#if core.runningOf(message).length > 0}
            <!-- What each came to shows once all of them are done. -->
            <ul class="calls" aria-label={t('chat.calls')} aria-busy="true">
              {#each core.runningOf(message) as tool, i (i)}
                <li class="call"><Icon name="tool" size={12} /><span class="tool">{tool}</span></li>
              {/each}
              <li><Working busy text={t('chat.callsRunning')} /></li>
            </ul>
          {/if}
          {#if message.calls.length > 0}
            <!-- F-202: the tools the reply called, and what came of each. -->
            <ul class="calls" aria-label={t('chat.calls')}>
              <!-- The model names the ids, so they may repeat: the list is keyed by place. -->
              {#each message.calls as call, i (i)}
                <li class="call" data-state={call.state} title={call.detail ?? ''}>
                  <Icon name="tool" size={12} /><span class="tool">{call.tool}</span>
                  <span class="outcome">{outcome(call)}</span>
                  {#if call.detail}<span class="detail">{call.detail}</span>{/if}
                  <!-- F-214: where it failed, and the fixes the core gave the model to choose from. -->
                  {#if call.place}
                    <span class="detail">{placeOf(call.place).filter(Boolean).join(' · ')}</span>
                  {/if}
                  {#if call.fixes.length > 0}
                    <ul class="offered" aria-label={t('fix.offered')}>
                      {#each call.fixes as fix, n (n)}<li>{fixText(call.place?.part ?? '', fix, t)}</li>{/each}
                    </ul>
                  {/if}
                </li>
              {/each}
            </ul>
          {/if}
          {#if message.verdict}
            {@const { held, all, waits } = tally(message.verdict.checks)}
            <!-- AD-18: the app's own word on the build, set apart from the
                 assistant's text so it never reads as part of it. -->
            <p class="verdict" data-all-hold={waits ? undefined : held === all}>
              {#if held === all}<Icon name="check" size={12} />{:else}<span class="dot" aria-hidden="true"></span>{/if}
              <span>{t(waits ? 'chat.verdictWaits' : 'chat.verdict', { held: String(held), all: String(all) })}</span>
            </p>
          {/if}
          <!-- F-206: the app's word on the pictures, too. -->
          {#if message.looked.length > 0}
            <p class="note looked">{t('chat.looked', { parts: partNames(message.looked).join(', ') })}</p>
          {/if}
          {#if message.taken_back}<p class="note taken-back">{t('chat.takenBack')}</p>{/if}
          {#each chat.offers.filter((o) => o.reply === message.id) as offer (offer.at)}
            <OfferCard {offer} />
          {/each}
          {#each chat.plans.filter((p) => p.reply === message.id) as plan (plan.reply)}
            <PlanCard {plan} onstart={toReply} />
          {/each}
          {#each chat.proposals.filter((p) => p.reply === message.id) as proposal (proposal.reply)}
            <ProposalCard {proposal} />
          {/each}
          {#if confirming && ask && confirming.reply === message.id}
            {@const call = inputText(confirming.input)}
            <div class="confirm card" role="group" aria-label={t('chat.confirm')}>
              <p class="ask">{ask.text}</p>
              <!-- The call is what runs. It is folded where the text says all of it, for each call anew. Unfolded, it pushes the buttons down: they come back into sight. -->
              {#key `${confirming.tool} ${call}`}
                <details open={!ask.whole} ontoggle={({ currentTarget }) => currentTarget.open && currentTarget.nextElementSibling?.scrollIntoView({ block: 'nearest' })}>
                  <summary>{t('chat.confirmCall', { tool: confirming.tool })}</summary>
                  <pre class="input" aria-label={t('chat.confirmInput')}>{call}</pre>
                </details>
              {/key}
              <div class="row">
                <span class="spacer"></span>
                <ActionButton id="chat.decline" variant="text" tone="secondary" />
                <ActionButton id="chat.allow" variant="text" tone="primary" />
              </div>
            </div>
          {/if}
          {#if questions && questions.reply === message.id}
            <div class="questions card" role="group" aria-label={t('chat.questions')}>
              <p class="note">{t('chat.questionsHint')}</p>
              <QuestionFields items={questions.items} of={String(message.id)} bind:answers onenter={() => actions.run('chat.answer')} />
              <div class="row">
                <span class="spacer"></span>
                <ActionButton id="chat.answerDefaults" variant="text" tone="secondary" />
                <ActionButton id="chat.answer" variant="text" tone="primary" />
              </div>
            </div>
          {/if}
          {#if ending(message)}
            <p class="note" title={message.state === 'retried' ? message.error?.detail : undefined}>{ending(message)}</p>
          {/if}
          {#if message.state === 'failed' && message.error}
            <p class="note failed" role="alert">
              {failureMessage(message.error.code)}
              <span class="detail">{message.error.detail}</span>
            </p>
            {#if broke(message.error.code)}<ReportLink />{/if}
          {/if}
        </li>
      {/if}
    {:else}
      <li class="start">
        {#if open && !chat.model && core.clients.connected[0]}
          {t('chat.startProgram', { program: core.clients.connected[0].name })}
        {:else}
          {t(open ? (chat.model ? 'chat.start' : 'chat.connect') : 'chat.noProject')}
        {/if}
        {#if !chat.model}
          <!-- F-300: the model menu below picks the model; Settings, AI providers sets up each way to one. -->
          <span class="connect"><ActionButton id="settings.section.providers" variant="text" tone="secondary" /></span>
        {/if}
      </li>
    {/each}
  </ol>
  <div class="composer">
    {#if confirming}
      <!-- F-209: a tool call waits for the user's click in the card above. -->
      <p class="note waits">{t('chat.confirmLocked')}</p>
    {/if}
    <!-- D-11: the conversation goes on when its file cannot be written. -->
    {#if core.chats.save_error !== null}
      <p class="note limit" data-testid="chat-not-kept" title={core.chats.save_error}>{t('chats.notKept')}</p>
    {/if}
    <!-- NF-12: whoever shared the project may have written this conversation. -->
    {#if core.chats.foreign}
      <p class="note limit" data-testid="chat-foreign">{t('chats.foreign')}</p>
    {/if}
    {#if imagesLeftOut}
      <p class="note limit" data-testid="no-images">{t('chat.noImagesNote')}</p>
    {/if}
    {#if chat.model !== null && !chat.abilities.tools}
      <p class="note limit" data-testid="no-tools">{t('chat.noToolsNote')}</p>
    {/if}
    {#each warnings as warning (warning)}
      <!-- F-305: warn before the assistant stops. -->
      <div class="warning" data-testid="cost-warning">
        <p class="note limit" role="status">{warning}</p>
        <ActionButton id="settings.section.providers" variant="text" />
      </div>
    {/each}
    {#if locked}
      <!-- F-205: the change waits for the user; the card above offers the same. -->
      <div class="locked" data-paused={paused} role="group" aria-label={t('plan.decision')}>
        <p class="note">{t(paused ? 'plan.pausedLocked' : 'plan.locked')}</p>
        <ActionButton id="chat.reject" variant="text" tone="secondary" />
        <ActionButton id="chat.accept" variant="text" tone={paused ? 'secondary' : 'primary'} />
        {#if paused}<ActionButton id="chat.goOn" variant="text" tone="primary" />{/if}
      </div>
    {/if}
    {#if run}
      <!-- F-215: the stages wait for the user, who ticks the ones to keep in the card above. -->
      <div class="locked" role="group" aria-label={t('run.decision')}>
        <p class="note">{t('run.locked')}</p>
        {#if run.can_go_on}<ActionButton id="chat.run.goOn" variant="text" tone="secondary" />{/if}
      </div>
    {/if}
    {#if core.previewed}
      <!-- F-214, F-505, F-114: the card of the fix or the version over the model has the buttons, and the Optimize tab its own. -->
      <p class="note" role="status">{t(LOCKED[core.previewed])}</p>
    {/if}
    {#if waiting !== null}
      <!-- NF-05: a message starts at once unless the core is at work on the model; then this says on what. -->
      <p class="wait" data-testid="turn-wait"><Working busy text={waiting} /></p>
    {/if}
    <!-- F-215: how the next plan is built. -->
    <ModeButtons label={t('work.switch')} buttons={MODES.map((mode) => ({ mode, action: `chat.mode.${mode}` }))} />
    <!-- The message box is a raised card: what goes with the message, the text, and its buttons. -->
    <div class="box">
      {#if core.selectedRefs.length > 0 || chat.draft.length > 0}
        <div class="attached">
          {#if core.selectedRefs.length > 0}
            <div class="chip selection" title={t('chat.withSelectionTitle')}>
              <span class="label">{t('chat.withSelection')}: {core.selectedRefs.map((selected) => selectionLabel(selected)).join(', ')}</span>
              <!-- The view has the action, and there is none without WebGL 2. -->
              {#if actions.has('selection.clear')}<ActionButton id="selection.clear"><Icon name="close" size={12} /></ActionButton>{/if}
            </div>
          {/if}
          {#each chat.draft as image (image.id)}
            <div class="chip">
              <Icon name="image" size={12} />
              <span class="label">{image.name}, {size(image)}</span>
              <ActionButton id={`chat.detach.${image.id}`}><Icon name="close" size={12} /></ActionButton>
            </div>
          {/each}
        </div>
      {/if}
      <textarea
        bind:this={box}
        bind:value={text}
        rows="3"
        placeholder={chat.program === null ? t('chat.placeholder') : t('chat.placeholderProgram', { program: chat.program })}
        aria-label={t('chat.message')}
        disabled={!open || !answered || locked || run !== null || core.previewed !== null || confirming !== null}
        {onkeydown}
      ></textarea>
      <div class="row">
        <ActionButton id="chat.attach"><Icon name="attach" /></ActionButton>
        <ModelMenu />
        <span class="spacer"></span>
        <span class="go">
          {#if stoppable}
            <ActionButton id="chat.stop"><Icon name="stop" /></ActionButton>
          {:else}
            <ActionButton id="chat.send"><Icon name="send" /></ActionButton>
          {/if}
        </span>
      </div>
    </div>
  </div>
</div>

<style>
  .chat {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .messages {
    /* Its hidden words for screen readers scroll with it: they must not make the page longer, or a jump elsewhere scrolls the window. */
    position: relative;
    flex: 1;
    min-height: 0;
    overflow: auto;
    list-style: none;
    margin: 0;
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .message {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  /* The user's message is a tinted bubble on the right; the assistant's text
     is a raised card on the left, with its plan and checks below it. */
  .message.user {
    align-self: flex-end;
    align-items: flex-end;
    max-width: 88%;
    box-sizing: border-box;
    padding: 8px 12px;
    background: var(--bubble);
    border: 1px solid var(--bubble-line);
    border-radius: 12px 12px 4px 12px;
  }
  /* What the app wrote to start a stage: a heading over what follows, no bubble. */
  .message.user.stage {
    align-self: stretch;
    align-items: stretch;
    max-width: none;
    padding: 6px 0 0;
    background: none;
    border: 0;
    border-top: 1px solid var(--divider);
    border-radius: 0;
  }
  .head {
    margin: 0;
    font-size: 13px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .message.assistant > .text {
    align-self: flex-start;
    max-width: 94%;
    box-sizing: border-box;
    padding: 8px 12px;
    background: var(--card);
    border: 1px solid var(--card-line);
    border-radius: 4px 12px 12px 12px;
    box-shadow: var(--elev-1);
  }
  /* The model that gave the reply. */
  .from {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .by {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--accent);
    flex: none;
  }
  .who {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .text {
    margin: 0;
    overflow-wrap: anywhere;
    line-height: 1.45;
  }
  p.text {
    white-space: pre-wrap;
  }
  .caret {
    display: inline-block;
    width: 6px;
    height: 1em;
    margin-left: 2px;
    vertical-align: text-bottom;
    background: var(--accent);
    animation: blink 1s steps(2) infinite;
  }
  @keyframes blink {
    50% {
      opacity: 0;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .caret {
      animation: none;
    }
  }
  .note {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
  .facts {
    font-size: 12px;
    color: var(--muted);
  }
  .facts summary {
    cursor: pointer;
  }
  .facts p {
    margin: 4px 0 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .thinking {
    font-style: italic;
    color: var(--muted);
  }
  .text .thinking:not(:first-child) {
    margin-left: 6px;
  }
  .note.limit {
    color: var(--warn);
  }
  .note.failed {
    color: var(--bad);
    display: flex;
    flex-direction: column;
  }
  .verdict {
    align-self: flex-start;
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 2px 0 0;
    padding: 5px 10px;
    border: 1px solid var(--card-line);
    border-radius: 8px;
    font-size: 12px;
    background: var(--ok-soft);
  }
  /* All checks hold: a green check on a soft green band. Not all hold: a
     warning dot on a soft warning band with a warning line, so it stands out.
     What waits for a later stage is neither. */
  .verdict:not([data-all-hold]) {
    background: var(--panel);
  }
  .verdict:not([data-all-hold]) .dot {
    background: var(--muted);
  }
  .verdict[data-all-hold='true'] {
    color: var(--ok);
  }
  .verdict span:not(.dot) {
    color: var(--text);
  }
  .verdict[data-all-hold='false'] {
    border-color: var(--warn);
    background: var(--warn-soft);
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex: none;
    background: var(--warn);
  }
  .detail {
    color: var(--muted);
  }
  /* The tools the reply called, as a trace sunk into the well. */
  .calls {
    list-style: none;
    margin: 0;
    padding: 6px 10px;
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 12px;
    background: var(--sunken);
    border-radius: 6px;
  }
  .call {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    color: var(--muted);
  }
  .call .tool {
    font-family: var(--mono, monospace);
    color: var(--text);
  }
  .call[data-state='failed'] .outcome,
  .call[data-state='not_run'] .outcome {
    color: var(--bad);
  }
  .call .detail {
    flex-basis: 100%;
    padding-left: 18px;
    overflow-wrap: anywhere;
  }
  .offered {
    flex-basis: 100%;
    margin: 0;
    padding-left: 32px;
    overflow-wrap: anywhere;
  }
  /* In the user's bubble, which gives it its tint. */
  .answers {
    margin: 0;
    display: grid;
    gap: 2px;
  }
  .answers dt {
    font-size: 12px;
    color: var(--muted);
  }
  .answers dd {
    margin: 0 0 4px;
    overflow-wrap: anywhere;
  }
  .proposal {
    margin-left: 6px;
    font-size: 11px;
    color: var(--muted);
  }
  .questions {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 12px;
  }
  .questions .row {
    gap: 6px;
  }
  .confirm {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 12px;
    border-color: var(--warn);
  }
  .confirm .ask {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .confirm details {
    font-size: 12px;
  }
  .confirm summary {
    cursor: pointer;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .confirm .input {
    margin: 6px 0 0;
    max-height: 160px;
    overflow: auto;
    padding: 6px 8px;
    font-size: 12px;
    background: var(--sunken);
    border-radius: 6px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .confirm .row {
    gap: 6px;
  }
  .waits {
    padding: 0 2px 6px;
  }
  .start {
    color: var(--muted);
  }
  .connect {
    display: block;
    margin-top: 6px;
  }
  .chips {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    box-sizing: border-box;
    max-width: 100%;
    padding: 2px 4px 2px 8px;
    border: 1px solid var(--card-line);
    border-radius: 6px;
    background: var(--card);
    font-size: 12px;
    color: var(--muted);
  }
  .chips .chip {
    padding-right: 8px;
  }
  .gone::before {
    content: '· ';
  }
  .label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .wait {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .composer {
    position: relative;
    border-top: 1px solid var(--divider);
    padding: 10px 12px 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    background: var(--panel);
  }
  .box {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 0 0 6px;
    background: var(--card);
    border: 1px solid var(--input-border);
    border-radius: 10px;
    box-shadow: var(--elev-1);
  }
  /* The box shows the focus of what is inside it, as a 2 px accent line. */
  .box:focus-within {
    border-color: var(--accent);
    box-shadow:
      var(--elev-1),
      0 0 0 1px var(--accent);
  }
  .locked {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .locked .note {
    flex: 1;
  }
  /* Three buttons leave no room beside them. */
  .locked[data-paused='true'] {
    flex-wrap: wrap;
  }
  .locked[data-paused='true'] .note {
    flex-basis: 100%;
  }
  .warning {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 4px 4px 10px;
    border: 1px solid var(--card-line);
    border-radius: 8px;
    background: var(--warn-soft);
  }
  .warning .note {
    flex: 1;
  }
  .attached {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .attached :global(button.ib) {
    width: 20px;
    height: 20px;
  }
  /* The text area and the attachments take the box's inner space up to its
     edge, so a click anywhere above the buttons reaches the text. */
  .box > .attached {
    padding: 8px 8px 0 10px;
  }
  .box > .row {
    padding: 0 8px 0 10px;
  }
  /* The box grows with a long message, such as the first-run guide's
     request, so the user can read it whole before sending it. A webview
     that cannot size a field by its content keeps the three rows. */
  textarea {
    field-sizing: content;
    min-height: calc(3lh + 8px);
    max-height: min(300px, 40vh);
    resize: none;
    font: inherit;
    color: inherit;
    background: none;
    border: 0;
    border-radius: 10px 10px 0 0;
    padding: 8px 8px 0 10px;
  }
  .box > .attached + textarea {
    padding-top: 0;
    border-radius: 0;
  }
  textarea:focus-visible {
    outline: none;
  }
  textarea:disabled {
    cursor: not-allowed;
  }
  /* Send and Stop are the box's filled button. */
  .go :global(.ib),
  .go :global(.ib:hover:not(:disabled)) {
    width: 30px;
    height: 30px;
    border-radius: 7px;
    background: var(--primary-bg);
    color: var(--primary-fg);
  }
  .go :global(.ib:hover:not(:disabled)) {
    opacity: 0.88;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .spacer {
    flex: 1;
  }
</style>
