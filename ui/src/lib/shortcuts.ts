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
export type KeyPress = Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'altKey' | 'shiftKey' | 'metaKey'>;

/**
 * The shortcut text for a key press, or `null` for a press of a modifier
 * alone. Letters come from `event.key`, so Ctrl+Z is the key labelled Z on
 * any keyboard layout. The Meta key never forms a shortcut: Windows and Linux
 * keep it for the system.
 */
export function shortcutOf(event: KeyPress): string | null {
  const key = event.key;
  if (event.metaKey || key === 'Control' || key === 'Shift' || key === 'Alt' || key === 'Meta') {
    return null;
  }
  // AltGr reports Ctrl and Alt together. It types characters on German and
  // other layouts, so it is never a shortcut.
  if (event.ctrlKey && event.altKey) {
    return null;
  }
  const name = NAMED_KEYS[key] ?? (/^F\d{1,2}$/.test(key) ? key : key.length === 1 ? key.toUpperCase() : null);
  if (name === null) {
    return null;
  }
  const held: Record<Modifier, boolean> = { Ctrl: event.ctrlKey, Alt: event.altKey, Shift: event.shiftKey };
  // Shift is part of a typed character such as `?` or `:`, so it only counts
  // for letters, digits and named keys.
  if (key.length === 1 && !/[a-z0-9 ]/i.test(key)) {
    held.Shift = false;
  }
  return [...MODIFIERS.filter((m) => held[m]), name].join('+');
}

/** Whether `text` is a shortcut in the fixed form that `shortcutOf` gives. */
export function isShortcut(text: string): boolean {
  const parts = text.split('+');
  const key = parts.pop() ?? '';
  const order = parts.map((p) => MODIFIERS.indexOf(p as Modifier));
  const sorted = order.every((n, i) => n >= 0 && n > (order[i - 1] ?? -1));
  const known = Object.values(NAMED_KEYS).includes(key) || /^F\d{1,2}$/.test(key) || /^[^a-z]$/.test(key);
  return sorted && known && !(parts.includes('Ctrl') && parts.includes('Alt'));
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
