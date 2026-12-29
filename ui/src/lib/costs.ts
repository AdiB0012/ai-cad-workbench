// What the assistant's replies cost, as the window writes it (F-305). The
// core counts; this file only words its costs slice.
import type { ChatReached, CostTotal, PriceView, ProviderCosts } from './core';
import type { CoreState } from './core-state.svelte';
import { locale, t } from './i18n/index.svelte';
import { sourceName } from './project-actions';

/** An amount in US dollars, in the UI's language. A cost under a cent is not nothing: it shows as such. */
export function usd(amount: number): string {
  const format = new Intl.NumberFormat(locale(), { style: 'currency', currency: 'USD' });
  return amount > 0 && amount < 0.01 ? `< ${format.format(0.01)}` : format.format(amount);
}

/**
 * What is used of `allowed`, an amount the assistant stops at. While some of
 * it is left, the amount shows as many digits as say so: 9.7 cents of a
 * budget of ten cents are $0.097, not $0.10 (F-305).
 */
export function usedOf(used: number, allowed: number): string {
  if (used >= allowed) return usd(used);
  const digits = [2, 3, 4, 5, 6].find((d) => Number(used.toFixed(d)) < allowed) ?? 2;
  if (digits === 2) return usd(used);
  return new Intl.NumberFormat(locale(), { style: 'currency', currency: 'USD', minimumFractionDigits: digits, maximumFractionDigits: digits }).format(used);
}

/** A price in US dollars, with all its digits: a cent more or less per million tokens matters. */
export function price(amount: number): string {
  return new Intl.NumberFormat(locale(), { style: 'currency', currency: 'USD', maximumFractionDigits: 6 }).format(amount);
}

export function count(tokens: number): string {
  return tokens.toLocaleString(locale());
}

/** What `total` cost, or that no price is known for any of it. */
export function costOf(total: CostTotal): string {
  return total.cost_usd === 0 && total.unpriced_tokens > 0 ? t('cost.unknown') : usd(total.cost_usd);
}

/** The ledger's month in words, such as December. */
export function monthName(month: string | null): string {
  const at = month === null ? Number.NaN : Date.parse(`${month}-01T00:00:00Z`);
  if (Number.isNaN(at)) return t('cost.month');
  return new Intl.DateTimeFormat(locale(), { month: 'long', timeZone: 'UTC' }).format(at);
}

/** The costs of the adapter the assistant uses. */
export function costsInUse(core: CoreState): ProviderCosts | null {
  return core.costs.providers.find((p) => p.provider === core.models.provider) ?? null;
}

/** Whether a model with this price costs nothing: also one the user set to zero. The core's budget does not hold it. */
export function costsNothing(price: PriceView): boolean {
  return price.input_usd_per_mtok === 0 && price.output_usd_per_mtok === 0;
}

/**
 * What to warn about before the assistant stops (F-305): the limits the
 * request comes near, and the budget of the provider in use. A model that
 * costs nothing is not held by the budget.
 */
export function costWarnings(core: CoreState): string[] {
  const out = core.chat.nearing.flatMap((near) => nearingText(near) ?? []);
  const own = costsInUse(core);
  if (own?.budget && own.budget.state !== 'ok' && !costsNothing(own.price)) {
    out.push(
      t(own.budget.state === 'reached' ? 'cost.budget.reached' : 'cost.budget.near', {
        provider: t(sourceName(core.models, own.provider)),
        used: usedOf(own.budget.used_usd, own.budget.allowed_usd),
        allowed: usd(own.budget.allowed_usd),
        month: monthName(core.costs.month),
      }),
    );
  }
  return out;
}

function nearingText(near: ChatReached): string | null {
  if (near.limit === 'run_cost') return t('cost.nearing.run', { used: usedOf(near.used, near.allowed), allowed: usd(near.allowed) });
  if (near.limit === 'cost') return t('cost.nearing.cost', { used: usedOf(near.used, near.allowed), allowed: usd(near.allowed) });
  if (near.limit === 'tokens') return t('cost.nearing.tokens', { used: count(near.used), allowed: count(near.allowed) });
  return null;
}

/**
 * Which limit ended a turn and what it allowed, in the UI's language: a
 * count, minutes, or US dollars (F-209). The time of a turn in a run is that
 * of the run (F-215).
 */
export function limitNote(reached: ChatReached, inRun = false): string {
  const money = reached.limit === 'cost' || reached.limit === 'budget' || reached.limit === 'run_cost';
  const number = new Intl.NumberFormat(locale(), {
    minimumFractionDigits: money ? 2 : 0,
    maximumFractionDigits: money ? 2 : 0,
  });
  return t(inRun && reached.limit === 'time' ? 'chat.limit.run_time' : `chat.limit.${reached.limit}`, { allowed: number.format(reached.allowed), used: number.format(reached.used) });
}
