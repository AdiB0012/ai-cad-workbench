import { afterEach, describe, expect, it } from 'vitest';
import type { MadeFor, NozzleMaterial } from './core';
import { setLocale, t } from './i18n/index.svelte';
import { madeForLine } from './target';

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

  it('names what an imported nozzle is made of, where the slicer says it (F-500)', () => {
    const nozzle = (nozzle_material: NozzleMaterial): MadeFor => ({ ...P1S, target: { ...P1S.target!, nozzle_material } });
    expect(madeForLine(nozzle('brass'), t)).toContain(' · 0.4 mm brass nozzle · ');
    expect(madeForLine(nozzle('tungsten_carbide'), t)).toContain(' · 0.4 mm tungsten carbide nozzle · ');
    expect(madeForLine(nozzle('unknown'), t)).toContain(' · 0.4 mm nozzle · ');
  });

  it('names a target that cannot be read', () => {
    const broken: MadeFor = { name: 'mine', own: true, target: null, error: 'does not read' };
    expect(madeForLine(broken, t)).toBe('target mine, which cannot be read');
  });
});
