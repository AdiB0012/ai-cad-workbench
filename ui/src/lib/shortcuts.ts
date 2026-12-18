// Keyboard shortcuts for registered actions (spec section 7, key
// interactions). A shortcut is written as modifiers and one key, joined by
// `+`, in a fixed order: `Ctrl+Shift+Z`, `Ctrl+K`, `F`.
import type { MessageKey } from './i18n/index.svelte';

const MODIFIERS = ['Ctrl', 'Alt', 'Shift'] as const;
type Modifier = (typeof MODIFIERS)[number];

/** Keys that the shortcut text names by a word instead of the character. */
const NAMED_KEYS: Record<string, string> = {
  ' ': 'Space',
  Escape: 'Escape',
  Enter: 'Enter',
  Tab: 'Tab',
  Delete: 'Delete',
  Backspace: 'Backspace',
  ArrowUp: 'ArrowUp',
  ArrowDown: 'ArrowDown',
  ArrowLeft: 'ArrowLeft',
  ArrowRight: 'ArrowRight',
};

/** The parts of a `KeyboardEvent` that make a shortcut. */
export type KeyPress = Pick<KeyboardEvent, 'key' | 'code' | 'ctrlKey' | 'altKey' | 'shiftKey' | 'metaKey'>;

function isNamed(name: string): boolean {
  return Object.values(NAMED_KEYS).includes(name) || /^F\d{1,2}$/.test(name);
}

function isLetter(name: string): boolean {
  return name.length === 1 && /\p{L}/u.test(name);
}

/** A typed character as a shortcut names it: upper case where it has one. */
function charName(key: string): string {
  const upper = key.toUpperCase();
  return upper.length === 1 ? upper : key;
}

/**
 * The shortcut text for a key press, or `null` for a press of a modifier
 * alone. Letters come from `event.key`, so Ctrl+Z is the key labelled Z on
 * a QWERTY, QWERTZ or AZERTY keyboard. On a layout without Latin letters,
 * such as Russian, the key's place names it instead, as on a US keyboard.
 * The Meta key never forms a shortcut: Windows and Linux keep it for the
 * system.
 */
export function shortcutOf(event: KeyPress): string | null {
  let key = event.key;
  if (event.metaKey || key === 'Control' || key === 'Shift' || key === 'Alt' || key === 'Meta') {
    return null;
  }
  // AltGr reports Ctrl and Alt together. It types characters on German and
  // other layouts, so it is never a shortcut.
  if (event.ctrlKey && event.altKey) {
    return null;
  }
  const place = /^Key([A-Z])$/.exec(event.code);
  if (isLetter(key) && !/[a-z]/i.test(key) && place?.[1]) {
    key = place[1];
  }
  const name = NAMED_KEYS[key] ?? (/^F\d{1,2}$/.test(key) ? key : key.length === 1 ? charName(key) : null);
  if (name === null) {
    return null;
  }
  const held: Record<Modifier, boolean> = { Ctrl: event.ctrlKey, Alt: event.altKey, Shift: event.shiftKey };
  // For digits and symbols, Shift only picks the character: `?` is Shift+/
  // on a US keyboard, and the digits need Shift on a French one. So Shift
  // counts for letters and named keys only.
  if (!isLetter(name) && !isNamed(name)) {
    held.Shift = false;
  }
  return [...MODIFIERS.filter((m) => held[m]), name].join('+');
}

/**
 * Whether `text` is a shortcut that `shortcutOf` can give: modifiers in the
 * fixed order, then one key; never Ctrl and Alt together, and Shift only
 * with a letter or a named key.
 */
export function isShortcut(text: string): boolean {
  const match = /^((?:(?:Ctrl|Alt|Shift)\+)*)(.+)$/u.exec(text);
  const key = match?.[2];
  if (!match || key === undefined) {
    return false;
  }
  const parts = (match[1] ?? '').split('+').filter(Boolean);
  const order = parts.map((p) => MODIFIERS.indexOf(p as Modifier));
  const sorted = order.every((n, i) => n > (order[i - 1] ?? -1));
  const known = isNamed(key) || (key.length === 1 && key.trim() !== '' && charName(key) === key);
  const shiftAllowed = !parts.includes('Shift') || isLetter(key) || isNamed(key);
  return sorted && known && shiftAllowed && !(parts.includes('Ctrl') && parts.includes('Alt'));
}

/** Whether a press of `shortcut` in a text field belongs to the field. */
export function belongsToTextField(shortcut: string): boolean {
  // Plain typing, Shift+letter and the editing keys stay in the field. So do
  // Ctrl+Z, Ctrl+Y and the clipboard keys, which undo and copy text there.
  if (!shortcut.startsWith('Ctrl+')) {
    return true;
  }
  return ['Ctrl+Z', 'Ctrl+Shift+Z', 'Ctrl+Y', 'Ctrl+A', 'Ctrl+C', 'Ctrl+V', 'Ctrl+X'].includes(shortcut);
}

/** Message keys for the modifier names, which differ by language (Strg). */
const MODIFIER_LABELS: Record<Modifier, MessageKey> = {
  Ctrl: 'key.ctrl',
  Alt: 'key.alt',
  Shift: 'key.shift',
};

/** The parts of a shortcut as the user reads them, in their language. */
export function shortcutLabel(shortcut: string, t: (key: MessageKey) => string): string[] {
  return shortcut.split('+').map((part) => {
    const modifier = MODIFIER_LABELS[part as Modifier];
    if (modifier) {
      return t(modifier);
    }
    return part === 'Space' ? t('key.space') : part;
  });
}

/** The shortcut as the user reads it, such as `Strg+Umschalt+Z`. */
export function shortcutText(shortcut: string, t: (key: MessageKey) => string): string {
  return shortcutLabel(shortcut, t).join('+');
}

/** The shortcut in the form of the `aria-keyshortcuts` attribute. */
export function ariaShortcut(shortcut: string): string {
  return shortcut.replace(/^Ctrl\+/, 'Control+');
}
