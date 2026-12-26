import { describe, expect, it } from 'vitest';
import type { ShoppingRow } from './core';
import { itemPrice, notedOf } from './prices';

const row = (more: Partial<ShoppingRow>): ShoppingRow => ({
  key: 'component.motor',
  item: { kind: 'component', size: null, style: null, length_mm: null, component: null },
  standard: null,
  count: 4,
  at: [],
  price: 50,
  pack: 2,
  supplier: 'Shop',
  packs: 2,
  cost: 100,
  library: null,
  ...more,
});

describe('what is noted for a row of the shopping list (F-409)', () => {
  it('is all the user typed in', () => {
    expect(itemPrice('component.motor', notedOf(row({})))).toEqual({ item: 'component.motor', price: 50, pack_count: 2, supplier: 'Shop' });
  });

  it('keeps the pack beside a price of the component library, which is not the user’s', () => {
    const library = { amount: 25, currency: 'EUR', counts: true };
    expect(itemPrice('component.motor', notedOf(row({ library })))).toEqual({ item: 'component.motor', pack_count: 2, supplier: 'Shop' });
    const typed = { ...library, counts: false };
    expect(notedOf(row({ library: typed })).price).toBe(50);
  });
});
