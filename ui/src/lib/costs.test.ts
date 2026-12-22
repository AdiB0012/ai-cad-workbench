import { afterEach, describe, expect, it } from 'vitest';
import { costOf, costsNothing, monthName, price, usd } from './costs';
import { setLocale } from './i18n/index.svelte';

// F-305: how the window words a cost.
describe('costs', () => {
  afterEach(() => setLocale('en'));

  it('writes US dollars in the language of the window', () => {
    expect(usd(1234.5)).toBe('$1,234.50');
    setLocale('de');
    expect(usd(1234.5)).toMatch(/^1\.234,50\s\$$/);
  });

  it('never rounds a cost to nothing', () => {
    expect(usd(0)).toBe('$0.00');
    expect(usd(0.0004)).toBe('< $0.01');
    expect(usd(0.01)).toBe('$0.01');
    expect(price(0.1)).toBe('$0.10');
    expect(price(0.075)).toBe('$0.075');
  });

  it('says when no price is known', () => {
    expect(costOf({ tokens: 10, cost_usd: 0, unpriced_tokens: 10 })).toBe('Unknown');
    expect(costOf({ tokens: 10, cost_usd: 0, unpriced_tokens: 0 })).toBe('$0.00');
  });

  it('knows a model that costs nothing, also when the user set it to zero', () => {
    const price = { model: 'big', state: 'set', long_prompt: null, source: null } as const;
    expect(costsNothing({ ...price, input_usd_per_mtok: 0, output_usd_per_mtok: 0 })).toBe(true);
    expect(costsNothing({ ...price, input_usd_per_mtok: 0, output_usd_per_mtok: 1 })).toBe(false);
    expect(costsNothing({ ...price, state: 'unknown', input_usd_per_mtok: null, output_usd_per_mtok: null })).toBe(false);
  });

  it('names the month the core counts, in UTC', () => {
    expect(monthName('2026-12')).toBe('December');
    expect(monthName(null)).toBe('this month');
    setLocale('de');
    expect(monthName('2026-01')).toBe('Januar');
  });
});
