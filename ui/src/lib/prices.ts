// What the user notes about the price of a thing on the shopping list
// (F-409): the price of one pack, how many pieces it holds, and who sells it.
// The core keeps it and works every sum out (AD-04); this file only reads
// what is typed.
import type { ItemPrice, ShoppingRow } from './core';
import { locale } from './i18n/index.svelte';

/** The most a pack costs, and the most pieces it holds, as `set_prices` takes them. */
export const MAX_PRICE = 1_000_000;
export const MAX_PACK = 100_000;
export const MAX_SUPPLIER_CHARS = 200;

/** The formats of the exported list. */
export type SheetFormat = 'csv' | 'xlsx';
export const SHEET_FORMATS: readonly { id: SheetFormat; name: 'shopping.csv' | 'shopping.xlsx' }[] = [
  { id: 'csv', name: 'shopping.csv' },
  { id: 'xlsx', name: 'shopping.xlsx' },
];

/** What the last export was of, in the place of a part's id, which has no hyphen. */
export const SHOPPING_LIST = 'shopping-list';

/** What the user noted. */
export interface Noted {
  price: number | null;
  pack: number;
  supplier: string | null;
}

/** What is noted for `row` now: a price from the component library is not the user's. */
export function notedOf({ price, pack, supplier, library }: ShoppingRow): Noted {
  return library?.counts ? { price: null, pack: 1, supplier } : { price, pack, supplier };
}

/** `noted` as `set_prices` takes it, where what is left out is nothing. */
export function itemPrice(item: string, { price, pack, supplier }: Noted): ItemPrice {
  return {
    item,
    ...(price !== null && { price }),
    ...(pack !== 1 && { pack_count: pack }),
    ...(supplier !== null && { supplier }),
  };
}

/**
 * The number in `text`, written with a point or a comma: `null` for an empty
 * field, and `NaN` for anything else, also for one with both signs, whose
 * meaning is open.
 */
export function typedNumber(text: string): number | null {
  const written = text.trim();
  if (written === '') return null;
  return /^\d+([.,]\d+)?$/.test(written) ? Number(written.replace(',', '.')) : Number.NaN;
}

/** The price in `text`: from 0 up, to the hundredth. */
export function typedPrice(text: string): number | null {
  const price = typedNumber(text);
  if (price === null) return null;
  const cents = Math.round(price * 100);
  return price <= MAX_PRICE && Math.abs(price * 100 - cents) < 1e-6 ? cents / 100 : Number.NaN;
}

/** The pieces of a pack in `text`: an empty field is 1. */
export function typedPack(text: string): number {
  const pack = typedNumber(text) ?? 1;
  return Number.isInteger(pack) && pack >= 1 && pack <= MAX_PACK ? pack : Number.NaN;
}

/** Who sells it, as `text` says. */
export function typedSupplier(text: string): string | null {
  return text.trim() || null;
}

/** A sum of money without its currency, to the hundredth. */
export function sum(amount: number): string {
  return new Intl.NumberFormat(locale(), { minimumFractionDigits: 2, maximumFractionDigits: 2, useGrouping: false }).format(amount);
}

/** A sum of money with its currency, as the language writes it, such as "€4.35" or "4,35 €". */
export function money(amount: number, currency: string): string {
  return new Intl.NumberFormat(locale(), { style: 'currency', currency, minimumFractionDigits: 2, maximumFractionDigits: 2 }).format(amount);
}

/** Every currency the window knows, by its three letters, with `now` among them. */
export function currencies(now: string): string[] {
  return [...new Set([...Intl.supportedValuesOf('currency'), now])].sort();
}
