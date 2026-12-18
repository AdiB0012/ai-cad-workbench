import { describe, expect, it } from 'vitest';
import en from './i18n/en.json';
import de from './i18n/de.json';
import type { MessageKey } from './i18n/index.svelte';
import {
  ariaShortcut,
  belongsToTextField,
  isShortcut,
  shortcutLabel,
  shortcutOf,
  shortcutText,
  type KeyPress,
} from './shortcuts';

function press(key: string, mods: Partial<Omit<KeyPress, 'key'>> = {}): KeyPress {
  return { key, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...mods };
}

describe('shortcutOf', () => {
  it('writes modifiers in a fixed order and letters in upper case', () => {
    expect(shortcutOf(press('k', { ctrlKey: true }))).toBe('Ctrl+K');
    expect(shortcutOf(press('Z', { ctrlKey: true, shiftKey: true }))).toBe('Ctrl+Shift+Z');
    expect(shortcutOf(press('f'))).toBe('F');
    expect(shortcutOf(press('1', { ctrlKey: true }))).toBe('Ctrl+1');
    expect(shortcutOf(press(',', { ctrlKey: true }))).toBe('Ctrl+,');
    expect(shortcutOf(press('F2'))).toBe('F2');
    expect(shortcutOf(press(' '))).toBe('Space');
    expect(shortcutOf(press('Escape'))).toBe('Escape');
  });

  it('takes the letter from the layout, so QWERTZ Ctrl+Z is the key labelled Z', () => {
    // On a German keyboard the Z key sits where QWERTY has Y; `key` is "z".
    expect(shortcutOf(press('z', { ctrlKey: true }))).toBe('Ctrl+Z');
  });

  it('gives nothing for a modifier alone, Meta, AltGr or an unknown key', () => {
    expect(shortcutOf(press('Control', { ctrlKey: true }))).toBeNull();
    expect(shortcutOf(press('Shift', { shiftKey: true }))).toBeNull();
    expect(shortcutOf(press('k', { metaKey: true }))).toBeNull();
    // AltGr+Q types @ on a German keyboard and reports Ctrl and Alt.
    expect(shortcutOf(press('@', { ctrlKey: true, altKey: true }))).toBeNull();
    expect(shortcutOf(press('Unidentified'))).toBeNull();
  });

  it('ignores Shift when it only picks a typed character', () => {
    // Shift+/ is "?" on a US keyboard, Shift+7 is "/" on a German one.
    expect(shortcutOf(press('?', { shiftKey: true }))).toBe('?');
    expect(shortcutOf(press('/', { ctrlKey: true, shiftKey: true }))).toBe('Ctrl+/');
  });

  it('round-trips with isShortcut', () => {
    for (const text of ['Ctrl+K', 'Ctrl+Shift+Z', 'F', 'Ctrl+1', 'Ctrl+,', 'Alt+Shift+F2', 'Space']) {
      expect(isShortcut(text), text).toBe(true);
    }
    for (const text of ['ctrl+k', 'Shift+Ctrl+Z', 'Ctrl+k', 'Ctrl+Alt+K', 'Cmd+K', 'Ctrl+', '']) {
      expect(isShortcut(text), text).toBe(false);
    }
  });
});

describe('text fields', () => {
  it('keep typing, editing and clipboard keys', () => {
    for (const shortcut of ['F', 'Shift+F', 'Space', 'Ctrl+Z', 'Ctrl+Shift+Z', 'Ctrl+C', 'Ctrl+V', 'Ctrl+A']) {
      expect(belongsToTextField(shortcut), shortcut).toBe(true);
    }
  });

  it('let the window shortcuts through', () => {
    for (const shortcut of ['Ctrl+K', 'Ctrl+B', 'Ctrl+,', 'Ctrl+1']) {
      expect(belongsToTextField(shortcut), shortcut).toBe(false);
    }
  });
});

describe('labels', () => {
  const tr = (catalog: Record<string, string>) => (key: MessageKey) => catalog[key] ?? key;

  it('name the modifiers in the UI language', () => {
    expect(shortcutText('Ctrl+Shift+Z', tr(en))).toBe('Ctrl+Shift+Z');
    expect(shortcutText('Ctrl+Shift+Z', tr(de))).toBe('Strg+Umschalt+Z');
    expect(shortcutLabel('Space', tr(de))).toEqual(['Leertaste']);
  });

  it('use the ARIA key names', () => {
    expect(ariaShortcut('Ctrl+Shift+Z')).toBe('Control+Shift+Z');
    expect(ariaShortcut('F')).toBe('F');
  });
});
