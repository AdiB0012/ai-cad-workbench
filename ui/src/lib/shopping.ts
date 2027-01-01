// The shopping list below the model (F-706): what its rows and notes say, and
// its actions. The core counts, weighs and adds up (AD-04); this file only
// puts it into words. Names of parts, components and suppliers come from the
// project's files and show as text (F-810).
import type { Actions } from './actions';
import type { PartSlicing, PrintedRow, ShoppingList, ShoppingRow } from './core';
import type { CoreState } from './core-state.svelte';
import { boughtName, boughtWhere } from './gist';
import { locale, t, type MessageKey } from './i18n/index.svelte';
import { partName } from './names.svelte';
import { SHEET_FORMATS, SHOPPING_LIST } from './prices';
import { selectBought } from './project-tree';
import { sliceState, whyNotSliced } from './slicing';
import type { View } from './view.svelte';

/** Grams, to 0.1 (F-608: the estimate is no better). */
export function grams(value: number): string {
  return t('shopping.grams', { mass: new Intl.NumberFormat(locale(), { minimumFractionDigits: 1, maximumFractionDigits: 1, useGrouping: false }).format(value) });
}

/** What a thing to buy is called. A screw nobody chose yet has no length, and says so. */
export function rowName({ item }: Pick<ShoppingRow, 'item'>): string {
  const name = boughtName(item);
  return item.kind === 'screw' && item.length_mm === null ? t('shopping.openLength', { screw: name }) : name;
}

/** The things to buy in the two groups of the list, each only while it has any. */
export function groupsOf({ bought }: ShoppingList): { title: MessageKey; rows: ShoppingRow[] }[] {
  // A bought gear stands with the motor it goes on, not with the screws, and so does a rod.
  const component = ({ item }: ShoppingRow) => ['component', 'gear', 'part'].includes(item.kind);
  const groups: { title: MessageKey; rows: ShoppingRow[] }[] = [
    { title: 'shopping.group.components', rows: bought.filter(component) },
    { title: 'shopping.group.fasteners', rows: bought.filter((row) => !component(row)) },
  ];
  return groups.filter((group) => group.rows.length > 0);
}

/** What has no price, by name, or `null` when everything has one. */
export function unpricedText(list: ShoppingList): string | null {
  const names = list.bought.filter((row) => row.price === null).map(rowName);
  return names.length === 0 ? null : t('shopping.unpriced', { items: names.join('; ') });
}

/** What the reader has to know beside the numbers: screws without a length or perhaps missing, and grams and print times that are. */
export function notesOf(list: ShoppingList, slicing: PartSlicing[]): string[] {
  const notes = list.bought
    .filter(({ item }) => item.kind === 'screw' && item.length_mm === null)
    .map(({ item, count }) => t('shopping.noLength', { thread: item.size ?? '', count }));
  for (const passing of list.passing) {
    notes.push(t('shopping.passing', { thread: passing.thread, holes: passing.holes, screws: passing.screws, parts: boughtWhere(passing) }));
  }
  for (const { material, unweighed } of list.filament) {
    if (unweighed > 0) notes.push(t('shopping.unweighed', { material, count: unweighed }));
  }
  if (list.untimed > 0 && !timing(slicing)) notes.push(t('shopping.untimed', { count: list.untimed }));
  return notes;
}

/** Why a part has no print time: the slicer is at it, or said why not. */
export function untimedText({ part }: PrintedRow, slicing: PartSlicing[]): { text: string; why: string | undefined } {
  const row = slicing.find((s) => s.part === part);
  if (row && sliceState(row) === 'waiting') return { text: t('shopping.timeWaits'), why: undefined };
  return { text: t('shopping.noTime'), why: row?.not_sliced ? whyNotSliced(row.not_sliced) : undefined };
}

/** Whether the slicer is still at one of the parts, so that the sum is not there yet. */
export function timing(slicing: PartSlicing[]): boolean {
  return slicing.some((row) => sliceState(row) === 'waiting');
}

/** Registers the exports of the list (NF-20). Its tab says how one went, so it opens. */
export function registerShoppingActions(actions: Actions, core: CoreState, view: View): void {
  for (const { id, name } of SHEET_FORMATS) {
    const params = () => ({ format: t(name) });
    actions.register({
      id: `shopping.export.${id}`,
      label: () => 'shopping.exportAs',
      title: () => 'shopping.exportTitle',
      params,
      enabled: () => core.project !== null && core.exporting === null,
      run: () => {
        view.showShopping();
        void core.exportShopping(id, t('shopping.exportAs', params()));
      },
    });
  }
  actions.register({
    id: `export.show.${SHOPPING_LIST}`,
    label: () => 'export.show',
    title: () => 'shopping.showFile',
    palette: false,
    enabled: () => core.exportedFile(SHOPPING_LIST) !== null,
    run: () => {
      const file = core.exportedFile(SHOPPING_LIST);
      if (file !== null) void core.showExport(file);
    },
  });
}

/**
 * Registers what selects each printed part and the features that ask for
 * each thing to buy, and returns what takes it out again. The palette finds
 * both by the project tree's own.
 */
export function registerShoppingRows(actions: Actions, core: CoreState, view: View): () => void {
  const whole = (id: string, part: string) =>
    actions.register({
      id,
      label: () => 'selection.selectPart',
      title: () => 'selection.selectPartTitle',
      params: () => ({ part: partName(part), id: part }),
      palette: false,
      run: () => {
        view.setHidden([part], false);
        void core.selectTarget({ part: { part } }, false);
      },
    });
  const parts = core.shopping.printed.map(({ part }) => whole(`shopping.part.${part}`, part));
  const bought = core.shopping.bought.map((row) => {
    const id = `shopping.select.${row.key}`;
    // A part the user buys is selected like one they print.
    if (row.item.part) return whole(id, row.item.part.id);
    return actions.register({
      id,
      label: () => 'bought.select',
      title: () => 'bought.selectTitle',
      params: () => ({ name: rowName(row), where: boughtWhere(row) }),
      palette: false,
      run: () => void selectBought(core, view, row),
    });
  });
  return () => [...parts, ...bought].forEach((remove) => remove());
}
