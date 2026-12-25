<script lang="ts">
  // F-305: a settings card's costs: what the provider's replies cost this
  // month, the budget for a month, and the price of the card's model. The
  // app knows the list prices of the Claude models; the user can set any
  // model's price. Claude on the user's plan costs nothing per token, so
  // its card shows only the tokens.
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { Failure, ModelProvider, Price } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { costOf, count, monthName, price as priceText, usedOf } from '../lib/costs';
  import { failureMessage, t } from '../lib/i18n/index.svelte';
  import { modelLabel, sourceName } from '../lib/project-actions';
  import ActionButton from './ActionButton.svelte';

  let { provider }: { provider: ModelProvider } = $props();

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');
  const own = $derived(core.costs.providers.find((p) => p.provider === provider) ?? null);
  const price = $derived(own?.price ?? null);
  const paid = $derived(provider !== 'claude_code');

  type Field = 'budget' | 'input' | 'output';
  /** What the user typed into each field, until it is saved. The prices are of `typedFor`. */
  let typed = $state<Partial<Record<Field, string>>>({});
  let typedFor = $state<string | null>(null);
  let busy = $state(false);
  /** Why the core refused the last change, or why the settings file did not keep it. */
  let failure = $state<Failure | null>(null);

  /** What the core holds, as the field shows it. A free model's zero price is no price the user set. */
  function held(field: Field): number | null {
    if (field === 'budget') return own?.budget?.allowed_usd ?? null;
    if (!price || price.state === 'free' || price.state === 'unknown') return null;
    return field === 'input' ? price.input_usd_per_mtok : price.output_usd_per_mtok;
  }

  /** The text in `field`: a price typed for another model does not count for this one. */
  function text(field: Field): string {
    const kept = field === 'budget' || typedFor === price?.model ? typed[field] : undefined;
    return kept ?? String(held(field) ?? '');
  }

  function type(field: Field, value: string): void {
    if (field !== 'budget' && typedFor !== (price?.model ?? null)) {
      typed.input = typed.output = undefined;
      typedFor = price?.model ?? null;
    }
    typed[field] = value;
  }

  /** The number in `field`; `null` when it is empty, `NaN` when it holds no number. */
  function number(field: Field): number | null {
    const written = text(field).trim().replace(',', '.');
    if (written === '') return null;
    const value = Number(written);
    // JSON has no infinity: it would go to the core as no number at all.
    return Number.isFinite(value) ? value : Number.NaN;
  }

  /** A field holds text that is no number: nothing is saved then. */
  const wrong = $derived((['budget', 'input', 'output'] as const).some((field) => Number.isNaN(number(field))));
  const budgetChanged = $derived(number('budget') !== held('budget'));
  const priceChanged = $derived(number('input') !== held('input') || number('output') !== held('output'));
  /** One of the price's two numbers is missing. */
  const half = $derived((number('input') === null) !== (number('output') === null));
  const ready = $derived(!busy && !wrong && !half && (budgetChanged || priceChanged));

  /** `io` says only that the settings file did not keep the change: the core uses it until the app closes. */
  function took(ok: boolean): boolean {
    failure = ok ? null : core.failure;
    return ok || failure?.code === 'io';
  }

  async function save(): Promise<void> {
    const model = price?.model;
    const budget = number('budget');
    const input = number('input');
    const output = number('output');
    failure = null;
    busy = true;
    try {
      if (budgetChanged) {
        if (!took(await core.setBudget(provider, budget))) return;
        typed.budget = undefined;
      }
      if (priceChanged && model) {
        // The settings file may have kept neither.
        const notKept: Failure | null = failure;
        const next: Price | null = input === null || output === null ? null : { input_usd_per_mtok: input, output_usd_per_mtok: output };
        if (!took(await core.setPrice(provider, model, next))) return;
        typed.input = typed.output = undefined;
        failure ??= notKept;
      }
    } finally {
      busy = false;
    }
  }

  async function reset(): Promise<void> {
    if (!price) return;
    busy = true;
    try {
      if (took(await core.setPrice(provider, price.model, null))) typed.input = typed.output = undefined;
    } finally {
      busy = false;
    }
  }

  // The card's actions need its fields, so they live here (NF-20).
  $effect.pre(() => {
    const removes = [
      actions.register({
        id: `costs.save.${provider}`,
        label: () => 'costs.save',
        title: () => 'costs.saveTitle',
        params: () => ({ provider: t(sourceName(core.models, provider)) }),
        palette: false,
        enabled: () => ready,
        run: () => void save(),
      }),
      actions.register({
        id: `costs.reset.${provider}`,
        label: () => 'costs.reset',
        title: () => 'costs.resetTitle',
        params: () => ({ model: price?.model ?? '' }),
        palette: false,
        enabled: () => !busy,
        run: () => void reset(),
      }),
    ];
    return () => removes.forEach((remove) => remove());
  });

  function onkeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' && !event.isComposing) {
      event.preventDefault();
      if (ready) actions.run(`costs.save.${provider}`);
    }
  }

  const month = $derived.by(() => {
    const name = monthName(core.costs.month);
    return name.charAt(0).toUpperCase() + name.slice(1);
  });
</script>

<!-- A text field, as a number field would rewrite `0.` while the user still types. The core checks the range. -->
{#snippet field(name: Field, placeholder: string)}
  <input
    id={`costs-${provider}-${name}`}
    type="text"
    inputmode="decimal"
    autocomplete="off"
    aria-invalid={Number.isNaN(number(name))}
    {placeholder}
    bind:value={() => text(name), (value) => type(name, value)}
    {onkeydown}
  />
{/snippet}

{#if own && price}
  <div class="costs" role="group" aria-labelledby={`costs-${provider}`}>
    <span id={`costs-${provider}`} class="title">{t('costs.title')}</span>
    <p class="totals" data-testid={`costs-${provider}`}>
      {#if paid}
        <span>{t('costs.month', { month, cost: costOf(own.month), count: count(own.month.tokens) })}</span>
        <span class="muted">{t('costs.sinceStart', { cost: costOf(own.since_start) })}</span>
      {:else}
        <span>{t('costs.monthFree', { month, count: count(own.month.tokens) })}</span>
        <span class="muted">{t('costs.sinceStartFree', { count: count(own.since_start.tokens) })}</span>
      {/if}
    </p>
    {#if own.month.unpriced_tokens > 0}
      <p class="note warn">{t('cost.unpriced', { count: count(own.month.unpriced_tokens) })}</p>
    {/if}
    {#if core.costs.error}
      <p class="note bad" role="alert">{t('costs.library')} <span class="detail">{core.costs.error.detail}</span></p>
    {/if}
    {#if paid}
      <div class="line">
        <label class="label" for={`costs-${provider}-budget`}>{t('costs.budget')}</label>
        {@render field('budget', t('costs.budgetNone'))}
        {#if own.budget}
          <span class={['muted', own.budget.state !== 'ok' && 'warn']} data-testid={`budget-${provider}`}>
            {t('costs.used', { used: usedOf(own.budget.used_usd, own.budget.allowed_usd) })}
          </span>
        {/if}
      </div>
      <p class="note">{t('costs.budgetAbout')}</p>
      {#if price.model !== ''}
        <div class="line price">
          <span class="label">{t('costs.price', { model: modelLabel(core.models, price.model) })}</span>
          <label class="muted" for={`costs-${provider}-input`}>{t('costs.input')}</label>
          {@render field('input', '')}
          <label class="muted" for={`costs-${provider}-output`}>{t('costs.output')}</label>
          {@render field('output', '')}
          {#if price.state === 'set'}<ActionButton id={`costs.reset.${provider}`} variant="text" />{/if}
        </div>
        <p class={['note', price.state === 'unknown' && 'warn']} data-testid={`price-${provider}`}>
          {t(`costs.price.${price.state}`, { source: price.source ?? '' })}
          {t('costs.price.about')}
          {#if price.long_prompt}
            {t('costs.longPrompt', {
              count: count(price.long_prompt.over_tokens),
              input: priceText(price.long_prompt.input_usd_per_mtok),
              output: priceText(price.long_prompt.output_usd_per_mtok),
            })}
          {/if}
        </p>
      {/if}
      {#if wrong}<p class="note bad" role="alert">{t('costs.number')}</p>{/if}
      {#if half}<p class="note bad" role="alert">{t('costs.price.pair')}</p>{/if}
      {#if failure}
        <p class="note bad" role="alert">
          {failure.code === 'io' ? t('costs.notKept') : failureMessage(failure.code)}
          <span class="detail">{failure.detail}</span>
        </p>
      {/if}
      <div class="foot"><ActionButton id={`costs.save.${provider}`} variant="text" tone="secondary" /></div>
    {/if}
  </div>
{/if}

<style>
  .costs {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-top: 6px;
    border-top: 1px solid var(--divider);
    font-size: 12px;
  }
  .title,
  .label,
  .muted {
    color: var(--muted);
  }
  .totals {
    margin: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 2px 14px;
    font-variant-numeric: tabular-nums;
  }
  .line {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px 8px;
  }
  .label {
    width: 150px;
    flex: none;
    overflow-wrap: anywhere;
  }
  input {
    width: 110px;
    box-sizing: border-box;
    font: inherit;
    font-size: 12px;
    color: var(--text);
    padding: 2px 6px;
    background: var(--card);
    border: 1px solid var(--input-border);
    border-radius: 6px;
  }
  .price input {
    width: 84px;
  }
  .note {
    margin: 0;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .warn {
    color: var(--warn);
  }
  .bad {
    color: var(--bad);
  }
  .detail {
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .foot {
    display: flex;
    justify-content: flex-end;
  }
</style>
