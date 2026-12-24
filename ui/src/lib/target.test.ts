import { afterEach, describe, expect, it } from 'vitest';
import type { MadeFor, NozzleMaterial } from './core';
import { setLocale, t } from './i18n/index.svelte';
import { MockPrinters } from './core/mock-printers';
import { mockTargets } from './core/mock-targets';
import { MockMaterials } from './core/mock-materials';
import { chosen, madeForLine, nozzleKey, pickOf, startOf, targetLine, whoseLine, withPrinter } from './target';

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
  kept: null,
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

  it('names what an imported nozzle is made of, where the slicer says it (F-500)', () => {
    const nozzle = (nozzle_material: NozzleMaterial): MadeFor => ({ ...P1S, target: { ...P1S.target!, nozzle_material } });
    expect(madeForLine(nozzle('brass'), t)).toContain(' · 0.4 mm brass nozzle · ');
    expect(madeForLine(nozzle('tungsten_carbide'), t)).toContain(' · 0.4 mm tungsten carbide nozzle · ');
    expect(madeForLine(nozzle('unknown'), t)).toContain(' · 0.4 mm nozzle · ');
  });

  it('names a target that cannot be read', () => {
    const broken: MadeFor = { name: 'mine', own: true, target: null, error: 'does not read', kept: null };
    expect(madeForLine(broken, t)).toBe('target mine, which cannot be read');
  });
});

describe('the line with whose target it is', () => {
  it('says so in one piece, also where there is no target', () => {
    expect(whoseLine('lid', P1S, t)).toBe(`Lid: made for ${madeForLine(P1S, t)}`);
    expect(whoseLine(null, null, t)).toBe('No target yet');
    expect(whoseLine('lid', null, t)).toBe('Lid: no target yet');
  });
});

describe('what the picker sets', () => {
  const choices = mockTargets(new MockPrinters().view(), new MockMaterials().view(), { parts: [], made_for: P1S });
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

  it('starts a target that cannot be used at the choices its entry still names', () => {
    const kept = {
      printer: 'bambu-lab-p1s',
      nozzle: { diameter_mm: 0.6, material: 'hardened_steel' as const },
      plate: 'glass',
      material: 'petg',
    };
    const broken: MadeFor = { name: 'mine', own: true, target: null, error: 'no such plate', kept };
    // The printer takes no such plate, so the picker shows the one it ships with.
    expect(startOf(broken, choices)).toEqual({
      printer: 'bambu-lab-p1s',
      nozzle: '0.6 hardened_steel',
      plate: 'textured_pei',
      material: 'petg',
    });
    const gone = { ...broken, kept: { ...kept, printer: 'gone', material: 'gone' } };
    expect(startOf(gone, choices)).toEqual({ printer: '', nozzle: '', plate: '', material: '' });
    expect(startOf(P1S, choices)).toEqual(pickOf(P1S));
  });

  it('has nothing to set while a choice is missing', () => {
    const none = pickOf(null);
    expect(chosen(none, choices)).toBeNull();
    const printer = withPrinter(none, p1p);
    expect(chosen(printer, choices)).toBeNull();
    expect(chosen({ ...printer, material: 'pla' }, choices)?.input).toMatchObject({ printer: 'bambu-lab-p1p' });
  });
});
