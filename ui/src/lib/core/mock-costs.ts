// The mocked core's costs (F-305): the ledger's totals, the built-in Claude
// prices, the prices and monthly budgets the user set, and what a turn may
// still cost. It mirrors crates/acw-app/src/costs.rs, the price table of
// crates/acw-gateway/src/price.rs and the turn's limits in
// crates/acw-agent, so the UI can be tried and tested without the app.
import type { ChatReached, ChatSpent, CostsView, CostTotal, Failure, Limits, ModelProvider, ModelsView, Price, PriceView } from './types';

/** The month every mocked reply falls in. */
const MONTH = '2026-12';

const SOURCE = 'https://platform.claude.com/docs/en/about-claude/pricing, 2026-12-23';

/** The share of a limit or a budget from which on the core warns. */
const WARN_SHARE = 0.8;

const FREE: Price = { input_usd_per_mtok: 0, output_usd_per_mtok: 0 };

const flat = (input: number, output: number): Price => ({ input_usd_per_mtok: input, output_usd_per_mtok: output });

/** The list price of each Claude model, and the higher one of its long prompts. */
const CLAUDE_PRICES: Record<string, Price & { long?: { over_tokens: number } & Price }> = {
  'claude-sonnet-5-6': flat(2, 10),
  'claude-sonnet-5-5': flat(2, 10),
  'claude-opus-5-6': flat(4, 20),
  'claude-opus-5-5': flat(4, 20),
  'claude-haiku-5-5': { ...flat(0.1, 0.5), long: { over_tokens: 100_000, ...flat(0.5, 2.5) } },
  'claude-fable-5-2': flat(8, 40),
};

const PROVIDERS: ModelProvider[] = ['claude_code', 'anthropic', 'openai_compatible'];

/** The tokens a mocked reply reports. */
export interface MockUsage {
  input_tokens: number;
  output_tokens: number;
}

export function noCost(): CostTotal {
  return { tokens: 0, cost_usd: 0, unpriced_tokens: 0 };
}

function add(to: CostTotal, tokens: number, cost: number | null): void {
  to.tokens += tokens;
  if (cost === null) to.unpriced_tokens += tokens;
  else to.cost_usd += cost;
}

/** The turn under way: its price and budget are those it started with. */
interface Turn {
  provider: ModelProvider;
  price: PriceView;
  budget: { allowed: number; used: number } | null;
  limits: Limits;
  spent: ChatSpent;
}

export class MockCosts {
  /** The prices the user set, by adapter and model. */
  private prices: Record<ModelProvider, Record<string, Price>> = { anthropic: {}, claude_code: {}, openai_compatible: {} };
  private budgets: Partial<Record<ModelProvider, number>> = {};
  private month = new Map<ModelProvider, CostTotal>();
  private sinceStart = new Map<ModelProvider, CostTotal>();
  private projects = new Map<string, CostTotal>();
  private turn: Turn | null = null;
  /** The open conversation's replies. */
  session = noCost();

  /** What `provider`'s model costs, as the core tells it: the user's price goes first. */
  price(models: ModelsView, provider: ModelProvider): PriceView {
    const model = models[provider].model;
    const view = (state: PriceView['state'], price: Price | null): PriceView => ({
      model,
      state,
      input_usd_per_mtok: price?.input_usd_per_mtok ?? null,
      output_usd_per_mtok: price?.output_usd_per_mtok ?? null,
      long_prompt: null,
      source: null,
    });
    if (provider === 'claude_code') return view('free', FREE);
    const set = this.prices[provider][model];
    if (set) return view('set', set);
    if (provider === 'openai_compatible') return models[provider].local ? view('free', FREE) : view('unknown', null);
    const list = CLAUDE_PRICES[model];
    if (!list) return view('unknown', null);
    return { ...view('built_in', list), long_prompt: list.long ?? null, source: SOURCE };
  }

  /** What is left of `provider`'s budget for the month; `null` without one. */
  left(provider: ModelProvider): number | null {
    const allowed = this.budgets[provider];
    return allowed === undefined ? null : Math.max(0, allowed - (this.month.get(provider)?.cost_usd ?? 0));
  }

  /** The slice, with the project in `folder`. */
  view(models: ModelsView, folder: string | null, error: Failure | null): CostsView {
    return {
      month: MONTH,
      providers: PROVIDERS.map((provider) => {
        const month = { ...(this.month.get(provider) ?? noCost()) };
        const allowed = this.budgets[provider];
        return {
          provider,
          month,
          since_start: { ...(this.sinceStart.get(provider) ?? noCost()) },
          budget:
            allowed === undefined
              ? null
              : {
                  allowed_usd: allowed,
                  used_usd: month.cost_usd,
                  state: month.cost_usd >= allowed ? 'reached' : month.cost_usd >= allowed * WARN_SHARE ? 'near' : 'ok',
                },
          price: this.price(models, provider),
        };
      }),
      project: { ...((folder !== null && this.projects.get(folder)) || noCost()) },
      error,
    };
  }

  /** Puts replies of earlier sessions in the ledger. */
  addEarlier(provider: ModelProvider, folder: string, tokens: number, cost: number | null): void {
    for (const [totals, key] of [
      [this.month, provider],
      [this.projects, folder],
    ] as [Map<string, CostTotal>, string][]) {
      const total = totals.get(key) ?? noCost();
      add(total, tokens, cost);
      totals.set(key, total);
    }
  }

  /** Starts a turn, or says why none starts: its provider's budget is used up. */
  startTurn(models: ModelsView, limits: Limits): Failure | null {
    const provider = models.provider ?? 'anthropic';
    const price = this.price(models, provider);
    const allowed = this.budgets[provider];
    const used = this.month.get(provider)?.cost_usd ?? 0;
    const held = allowed !== undefined && !(price.input_usd_per_mtok === 0 && price.output_usd_per_mtok === 0);
    if (held && used >= allowed) {
      return {
        code: 'budget_reached',
        detail: `this month's replies cost ${used.toFixed(2)} of ${allowed.toFixed(2)} US dollars`,
      };
    }
    this.turn = {
      provider,
      price,
      budget: held ? { allowed, used } : null,
      limits: { ...limits },
      spent: { tokens: 0, cost_usd: price.state === 'unknown' ? null : 0 },
    };
    return null;
  }

  /** Adds a reply of the turn to the ledger. */
  record(usage: MockUsage, folder: string): void {
    const turn = this.turn;
    if (!turn) return;
    const { price } = turn;
    const tokens = usage.input_tokens + usage.output_tokens;
    let cost: number | null = null;
    if (price.input_usd_per_mtok !== null && price.output_usd_per_mtok !== null) {
      const long = price.long_prompt && usage.input_tokens > price.long_prompt.over_tokens ? price.long_prompt : null;
      const input = long?.input_usd_per_mtok ?? price.input_usd_per_mtok;
      const output = long?.output_usd_per_mtok ?? price.output_usd_per_mtok;
      cost = (usage.input_tokens * input + usage.output_tokens * output) / 1_000_000;
    }
    turn.spent.tokens += tokens;
    if (cost !== null && turn.spent.cost_usd !== null) turn.spent.cost_usd += cost;
    add(this.session, tokens, cost);
    this.addEarlier(turn.provider, folder, tokens, cost);
    const since = this.sinceStart.get(turn.provider) ?? noCost();
    add(since, tokens, cost);
    this.sinceStart.set(turn.provider, since);
  }

  /** What the turn under way, or the last one, has used. */
  spent(): ChatSpent {
    return { ...(this.turn?.spent ?? { tokens: 0, cost_usd: null }) };
  }

  /** The limit the turn has reached, if any (F-209, F-305). */
  reached(): ChatReached | null {
    const turn = this.turn;
    if (!turn) return null;
    const { tokens, cost_usd: cost } = turn.spent;
    if (tokens >= turn.limits.tokens) return { limit: 'tokens', allowed: turn.limits.tokens, used: tokens };
    if (cost !== null && cost >= turn.limits.cost_usd) return { limit: 'cost', allowed: turn.limits.cost_usd, used: cost };
    if (cost !== null && turn.budget && turn.budget.used + cost >= turn.budget.allowed) {
      return { limit: 'budget', allowed: turn.budget.allowed, used: turn.budget.used + cost };
    }
    return null;
  }

  /** The limits the turn comes near. */
  nearing(): ChatReached[] {
    const turn = this.turn;
    if (!turn) return [];
    const near = (used: number, allowed: number) => used >= allowed * WARN_SHARE && used < allowed;
    const { tokens, cost_usd: cost } = turn.spent;
    const out: ChatReached[] = [];
    if (cost !== null && near(cost, turn.limits.cost_usd)) out.push({ limit: 'cost', allowed: turn.limits.cost_usd, used: cost });
    if (near(tokens, turn.limits.tokens)) out.push({ limit: 'tokens', allowed: turn.limits.tokens, used: tokens });
    return out;
  }

  /** Another conversation begins, or one goes on that has cost `session`. */
  newSession(session: CostTotal = noCost()): void {
    this.session = { ...session };
    this.turn = null;
  }

  setPrice(provider: ModelProvider, model: string, price: Price | null): Failure | null {
    const refused = paid(provider, 'price_invalid');
    if (refused) return refused;
    if (price === null) {
      delete this.prices[provider][model];
      return null;
    }
    const inRange = (value: number) => Number.isFinite(value) && value >= 0 && value <= 10_000;
    if (!inRange(price.input_usd_per_mtok) || !inRange(price.output_usd_per_mtok)) {
      return { code: 'price_invalid', detail: 'a price takes 0 to 10000 US dollars per million tokens' };
    }
    this.prices[provider][model] = { ...price };
    return null;
  }

  setBudget(provider: ModelProvider, usd: number | null): Failure | null {
    const refused = paid(provider, 'budget_invalid');
    if (refused) return refused;
    if (usd === null) {
      delete this.budgets[provider];
      return null;
    }
    if (!Number.isFinite(usd) || usd < 0.01 || usd > 100_000) {
      return { code: 'budget_invalid', detail: 'a monthly budget takes 0.01 to 100000 US dollars' };
    }
    this.budgets[provider] = usd;
    return null;
  }
}

/** Why `provider` takes neither a price nor a budget, or `null`. */
function paid(provider: ModelProvider, code: string): Failure | null {
  if (provider === 'claude_code') return { code, detail: "Claude on the user's plan costs nothing per token" };
  if (!PROVIDERS.includes(provider)) {
    return { code: 'model_invalid', detail: `"${String(provider)}" is not a provider the app has an adapter for` };
  }
  return null;
}
