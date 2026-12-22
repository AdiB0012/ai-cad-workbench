import { afterEach, describe, expect, it } from 'vitest';
import type { MadeFor } from './core';
import { setLocale, t } from './i18n/index.svelte';
import { mockTargets } from './core/mock-targets';
import { MockMaterials } from './core/mock-materials';
import { chosen, madeForLine, nozzleKey, pickOf, targetLine, withPrinter } from './target';

const P1S: MadeFor = {
  name: 'bambu_lab_p1s_0_4_stainless_steel_textured_pei_petg',
  own: false,
  target: {
    printer: { id: 'bambu-lab-p1s', name: 'Bambu Lab P1S' },
    nozzle_mm: 0.4,
    nozzle_material: 'stainless_steel',
    plate: { id: 'textured_pei', name: 'Bambu Textured PEI Plate' },
    material: { id: 'petg', name: 'PETG' },
    calibrated: false,
  },
  error: null,
};

describe('the "made for" line (F-800)', () => {
  afterEach(() => setLocale('en'));

  it('names the printer, nozzle, material and plate', () => {
    expect(madeForLine(P1S, t)).toBe('Bambu Lab P1S · 0.4 mm nozzle · PETG · Bambu Textured PEI Plate');
  });

  it("words the nozzle in the window's language (NF-19)", () => {
    setLocale('de');
    const hardened: MadeFor = { ...P1S, target: { ...P1S.target!, nozzle_material: 'hardened_steel' } };
    expect(madeForLine(hardened, t)).toContain('0,4-mm-Düse aus gehärtetem Stahl');
  });

  it('names a target that cannot be read', () => {
    const broken: MadeFor = { name: 'mine', own: true, target: null, error: 'does not read' };
    expect(madeForLine(broken, t)).toBe('target mine, which cannot be read');
  });
});

describe('what the picker sets', () => {
  const choices = mockTargets(new MockMaterials().view());
  const p1p = choices.printers.find((p) => p.id === 'bambu-lab-p1p')!;

  it('starts at the target and gives set_target every choice', () => {
    const pick = pickOf(P1S);
    expect(pick).toEqual({
      printer: 'bambu-lab-p1s',
      nozzle: '0.4 stainless_steel',
      plate: 'textured_pei',
      material: 'petg',
    });
    const all = chosen(pick, choices);
    expect(all?.input).toEqual({
      printer: 'bambu-lab-p1s',
      nozzle_mm: 0.4,
      nozzle_material: 'stainless_steel',
      plate: 'textured_pei',
      material: 'petg',
    });
    expect(all && targetLine(all.target, t)).toBe(madeForLine(P1S, t));
  });

  it('keeps the nozzle and the plate that another printer takes too', () => {
    const pick = { ...pickOf(P1S), nozzle: '0.6 hardened_steel', plate: 'cool' };
    expect(withPrinter(pick, p1p)).toEqual({ ...pick, printer: 'bambu-lab-p1p' });
  });

  it('takes the nozzle and the plate that ship with a printer without the old ones', () => {
    const printer = {
      id: 'other',
      name: 'Other',
      nozzles: [
        { diameter_mm: 0.6, material: 'hardened_steel' as const, included: false },
        { diameter_mm: 0.5, material: 'hardened_steel' as const, included: true },
      ],
      plates: [{ id: 'glass', name: 'Glass', included: true }],
    };
    const pick = withPrinter(pickOf(P1S), printer);
    expect(pick).toEqual({ printer: 'other', nozzle: nozzleKey(printer.nozzles[1]!), plate: 'glass', material: 'petg' });
  });

  it('has nothing to set while a choice is missing', () => {
    const none = pickOf(null);
    expect(chosen(none, choices)).toBeNull();
    const printer = withPrinter(none, p1p);
    expect(chosen(printer, choices)).toBeNull();
    expect(chosen({ ...printer, material: 'pla' }, choices)?.input).toMatchObject({ printer: 'bambu-lab-p1p' });
  });
});
