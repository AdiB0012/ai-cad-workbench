import { describe, expect, it } from 'vitest';
import { availableModes } from './modes';

describe('modes', () => {
  it('R1 shows Design and Print prep', () => {
    expect(availableModes(1).map((m) => m.id)).toEqual(['design', 'print']);
  });

  it('later releases add their modes in lifecycle order', () => {
    expect(availableModes(2).map((m) => m.id)).toEqual(['design', 'assemble', 'print']);
    expect(availableModes(3).map((m) => m.id)).toEqual(['design', 'assemble', 'print', 'analyze']);
  });
});
