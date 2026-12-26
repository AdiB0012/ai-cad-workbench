<script lang="ts">
  // Why a value is what it is (F-208), below the value the user asked about.
  // The core puts the answer together from the project's own records, so it
  // shows without a model connected too: how the number comes about, the
  // rule and the fit table behind it and whether that is calibrated, the
  // reason it was given, the parameters it follows, and who set it when. The
  // step that set it goes by the name it has in the History tab, and leads to
  // the conversation it came from (D-11).
  // It asks again when the model changes, so it never tells of an old value.
  // It takes the focus as it opens, so Escape closes it at once.
  import { getContext, onMount, untrack } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { EditResult, Explanation, GivenReason, SetBy, WhyQuestion } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { fitFrom, fitLine, hookLine, numberLine, reasonBy, ruleLine, setByLine, sourcesOf, stepOf, writtenLine } from '../lib/explain';
  import { chatOf, goToEntry, said } from '../lib/history';
  import { t } from '../lib/i18n/index.svelte';
  import { madeForLine } from '../lib/target';
  import type { View } from '../lib/view.svelte';
  import EditResultLine from './EditResultLine.svelte';

  let {
    id,
    question,
    what,
    onclose,
  }: {
    /** Tells its actions from those of another open answer. */
    id: string;
    question: WhyQuestion;
    /** What the user asked about, for a screen reader: "Diameter 4.404 mm". */
    what: string;
    onclose: () => void;
  } = $props();

  const core = getContext<CoreState>('core');
  const view = getContext<View>('view');
  const actions = getContext<Actions>('actions');

  /** The question as text: a new object of the same words asks nothing new. */
  const asked = $derived(JSON.stringify(question));
  let answer = $state.raw<EditResult | null | undefined>(undefined);
  $effect(() => {
    const input = JSON.parse(asked) as WhyQuestion;
    void [core.project?.revision, core.history.reading];
    let current = true;
    // Asking counts the calls under way, which is no reason to ask again.
    void untrack(() => core.read('explain_value', input)).then((result) => {
      if (current) answer = result;
    });
    return () => (current = false);
  });

  onMount(() => root?.focus({ preventScroll: true }));
  // The answer comes into sight once, below a row that may be the last one.
  let root = $state<HTMLElement>();
  let shown = false;
  $effect(() => {
    if (answer === undefined || shown || !root) return;
    shown = true;
    root.scrollIntoView({ block: 'nearest' });
  });

  const why = $derived(answer?.ok ? (answer.measure as Explanation) : null);
  /** What the numbers are for, in the words of the part's own line. */
  const madeFor = $derived.by(() => {
    if (!why?.made_for || !('part' in question)) return null;
    const { part } = question;
    const own = core.parts.find((p) => p.id === part)?.made_for;
    return own ? madeForLine(own, t) : why.made_for;
  });
  const rule = $derived(why && ruleLine(why));
  const fit = $derived(why && fitFrom(why));
  const hook = $derived(why && hookLine(why));
  const sources = $derived(why ? sourcesOf(why) : []);
  const written = $derived(why && (why.parameters?.length ?? 0) > 0 ? writtenLine(why) : '');
  /** A check's limit has nobody who set it. */
  const settable = $derived(!('check' in question));

  // The History tab's entries name the steps.
  $effect(() => {
    if (why?.set_by || why?.parameters?.some((p) => p.set_by)) void core.timeline.follow(core.history.stamp);
  });
  const entryOf = (set: SetBy) => stepOf(core.timeline.entries, set);
  const chatId = $derived(`why.chat.${id}`);
  const chat = $derived.by(() => {
    const entry = why?.set_by && entryOf(why.set_by);
    return entry && chatOf(core, entry) !== null ? entry : null;
  });
  $effect.pre(() => {
    if (chat === null) return;
    const entry = chat;
    return untrack(() =>
      actions.register({
        id: chatId,
        label: () => 'why.openChat',
        palette: false,
        run: () => void goToEntry(core, view, actions, entry),
      }),
    );
  });
</script>

{#snippet reason(given: GivenReason)}
  <span class="text">{t('why.quote', { text: given.text })}</span> <span class="by">{reasonBy(given)}</span>
{/snippet}

{#snippet setBy(set: SetBy)}
  {@const entry = entryOf(set)}
  {setByLine(set)}
  {#if entry && entry.label !== ''}<span class="by">{said(entry)}</span>{/if}
  {#if set.reason}<span class="text">{t('why.quote', { text: set.reason })}</span>{/if}
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  bind:this={root}
  class="why"
  role="group"
  tabindex="-1"
  aria-label={t('why.about', { what })}
  aria-busy={answer === undefined}
  onkeydown={(event) => {
    if (event.key !== 'Escape') return;
    event.stopPropagation();
    onclose();
  }}
>
  {#if answer === undefined}
    <p class="by" role="status">{t('why.waiting')}</p>
  {:else if answer === null}
    <p role="status">{t('why.failed')}</p>
  {:else if why === null}
    <EditResultLine result={answer} />
  {:else}
    <dl role="status">
      {#each why.numbers ?? [] as number (number.name)}
        {@const line = numberLine(number)}
        <dt class="number">{line.number}</dt>
        <dd>{line.from}</dd>
      {/each}
      {#if rule}
        <dt>{t('why.rule')}</dt>
        <dd>
          {rule}
          {#if hook}<span class="by">{hook}</span>{/if}
        </dd>
      {/if}
      {#if fit}
        <dt>{t('why.fit')}</dt>
        <dd>
          <strong>{fit}</strong>
          {#each why.fits ?? [] as row (row.value)}<span class="row">{fitLine(row)}</span>{/each}
        </dd>
      {/if}
      {#if madeFor}
        <dt>{t('why.madeFor')}</dt>
        <dd>{madeFor}</dd>
      {/if}
      {#if written}
        <dt>{t('why.written')}</dt>
        <dd>{written}</dd>
      {/if}
      {#each why.parameters ?? [] as parameter (parameter.name)}
        <dt>{t('why.follows')}</dt>
        <dd>
          <strong>{parameter.name}</strong>: {writtenLine(parameter)}
          {#if parameter.reason}<span class="row">{@render reason(parameter.reason)}</span>{/if}
          {#if parameter.set_by}<span class="row">{@render setBy(parameter.set_by)}</span>{/if}
        </dd>
      {/each}
      {#if why.reason}
        <dt>{t('why.reason')}</dt>
        <dd>{@render reason(why.reason)}</dd>
      {/if}
      {#if settable}
        <dt>{t('why.setBy')}</dt>
        <dd>
          {#if why.set_by}
            {@render setBy(why.set_by)}
            {#if chat}
              <button type="button" class="link" data-action={chatId} onclick={() => actions.run(chatId)}>{t('why.openChat')}</button>
            {/if}
          {:else}
            {t(core.history.reading ? 'why.reading' : 'why.nobody')}
          {/if}
        </dd>
      {/if}
    </dl>
    {#if answer.warnings.some((w) => w.code === 'NUMBERS_UNKNOWN')}<p>{t('why.unknown')}</p>{/if}
    {#if sources.length > 0}
      <details>
        <summary>{t('why.sources', { count: sources.length })}</summary>
        {#each sources as source (source)}<span class="source">{source}</span>{/each}
      </details>
    {/if}
  {/if}
</div>

<style>
  .why {
    flex: 1 0 100%;
    box-sizing: border-box;
    min-width: 0;
    margin: 2px 0 6px;
    padding: 6px 8px;
    border-left: 2px solid var(--accent);
    border-radius: 0 6px 6px 0;
    background: var(--card-head);
    font-size: 12px;
    color: var(--text);
    overflow-wrap: anywhere;
  }
  .why:focus {
    outline: none;
  }
  .why:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  p {
    margin: 0;
  }
  dl {
    display: block;
    margin: 0;
  }
  dt {
    color: var(--muted);
    font-weight: 600;
  }
  dt.number {
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }
  dd {
    margin: 0 0 4px;
  }
  strong {
    font-weight: 600;
  }
  .by {
    color: var(--muted);
  }
  .row,
  .source {
    display: block;
  }
  .source {
    margin: 2px 0 0 12px;
  }
  .link {
    display: block;
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    font-weight: 500;
    color: var(--accent);
    cursor: pointer;
  }
  .link:hover {
    text-decoration: underline;
  }
  details {
    color: var(--muted);
  }
  summary {
    cursor: pointer;
  }
</style>
