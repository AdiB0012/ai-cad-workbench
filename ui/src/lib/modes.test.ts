import { describe, expect, it } from 'vitest';
import { availableModes, MODES } from './modes';

describe('modes', () => {
  it('shows a tab for each mode the app has, in lifecycle order', () => {
    expect(availableModes().map((m) => m.id)).toEqual(['design', 'assemble', 'print', 'analyze']);
    expect(MODES.map((m) => m.id)).toEqual(['design', 'assemble', 'print', 'analyze']);
  });
});
