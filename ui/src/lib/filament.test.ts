import { afterEach, describe, expect, it } from 'vitest';
import type { MaterialsView, NeedReason, SuggestedMaterials, TargetChoices } from './core';
import core from './core/mock-filament.json';
import { mockMachine, mockSuggestMaterial, type FilamentQuestion } from './core/mock-filament';
import { MockMaterials } from './core/mock-materials';
import { MockPrinters } from './core/mock-printers';
import { mockTargets } from './core/mock-targets';
import { careLine, heatWrong, leftOutLine, question, reasonLine, withNeed } from './filament';
import { setLocale } from './i18n/index.svelte';

const library: MaterialsView = new MockMaterials().view();
const printers = new MockPrinters().view();
const choices: TargetChoices = mockTargets(printers, library, { made_for: null, parts: [] });

const suggest = (asked: FilamentQuestion): SuggestedMaterials => mockSuggestMaterial(asked, library, mockMachine(asked, null, printers));

afterEach(() => setLocale('en'));

describe('the mocked core', () => {
  it.each(core.answers)('ranks as the core does: $input', ({ input, measure }) => {
    expect(suggest(input as FilamentQuestion)).toEqual(measure);
  });

  it('ranks a material of the user by its own heat limit and the stiffness of the one it copies', () => {
    const mine = new MockMaterials();
    const added = mine.add('pla', 'PLA for heat');
    if (typeof added !== 'string') throw new Error('the mock took no copy');
    const values = mine.view().materials.find((m) => m.id === added)?.values;
    if (!values?.heat_limit) throw new Error('the copy has no values');
    mine.save(added, { ...values, heat_limit: { ...values.heat_limit, hdt_c: 130 } });
    const machine = mockMachine({ printer: 'bambu-lab-p1s' }, null, printers);
    const [first] = mockSuggestMaterial({ needs: ['heat', 'stiff'] }, mine.view(), machine).materials;
    expect(first).toMatchObject({ name: 'PLA for heat', recommended: true });
    expect(first?.reasons[1]?.stiffness_mpa).toBe(core.filament.pla.stiffness.mpa);
  });
});

describe('what the user says about the part', () => {
  it('is stiff or flexible, never both', () => {
    expect(withNeed(['heat', 'stiff'], 'flexible', true)).toEqual(['heat', 'flexible']);
    expect(withNeed(['flexible'], 'stiff', true)).toEqual(['stiff']);
    expect(withNeed(['heat', 'stiff'], 'stiff', false)).toEqual(['heat']);
    // In the picker's order, whatever is ticked first.
    expect(withNeed(['sun'], 'heat', true)).toEqual(['heat', 'sun']);
  });

  it('goes to the core with the printer and the nozzle picked now', () => {
    const pick = { printer: 'bambu-lab-p1s', nozzle: '0.6 hardened_steel', plate: 'textured_pei', material: 'pla' };
    expect(question({ needs: ['heat'], heat: '62,5' }, 'mount', pick, choices)).toEqual({
      needs: ['heat'],
      temperature_c: 62.5,
      part: 'mount',
      printer: 'bambu-lab-p1s',
      nozzle_mm: 0.6,
      nozzle_material: 'hardened_steel',
    });
    // A temperature typed before heat was taken off again does not count.
    expect(question({ needs: ['sun'], heat: '62' }, null, { ...pick, printer: '', nozzle: '' }, choices)).toEqual({ needs: ['sun'] });
    expect(question({ needs: [], heat: '62' }, null, pick, choices)).toBeNull();
  });

  it('knows a heat that is no number', () => {
    expect(['', ' ', '60', '62,5'].map(heatWrong)).toEqual([false, false, false, false]);
    expect(heatWrong('hot')).toBe(true);
  });
});

describe('the lines', () => {
  const reason = (r: Omit<NeedReason, 'need'>, need: NeedReason['need']) => reasonLine({ need, ...r });

  it('say why, with the value it rests on', () => {
    expect(reason({ grade: 'poor', softens_at_c: 57 }, 'heat')).toBe('Softens at 57 °C, too soon');
    expect(reason({ grade: 'unknown' }, 'heat')).toBe('Not known where it softens');
    expect(reason({ grade: 'good' }, 'sun')).toBe('Stands the sun');
    expect(reason({ grade: 'fair', strength_mpa: 45.8, wet_mpa: 13.7 }, 'load')).toBe('Fairly strong: 45.8 MPa across the layers, only 13.7 MPa when damp');
    setLocale('de');
    expect(reason({ grade: 'good', density_g_per_cm3: 1.04 }, 'lightweight')).toBe('Leicht: 1,04 g/cm³');
  });

  it('say every reason in both languages', () => {
    for (const language of ['en', 'de'] as const) {
      setLocale(language);
      for (const { measure } of core.answers as { measure: SuggestedMaterials }[]) {
        for (const suited of measure.materials) {
          const lines = suited.reasons.map(reasonLine);
          expect(lines.join('\n')).not.toMatch(/filament\.|\{\w+\}/);
        }
        for (const out of measure.left_out) expect(leftOutLine(out)).not.toMatch(/filament\.|\{\w+\}/);
      }
    }
  });

  it('say what to see to, and what the printer lacks', () => {
    const suited = { material: 'asa', name: 'ASA', recommended: true, reasons: [] };
    expect(careLine(suited)).toBe('');
    expect(careLine({ ...suited, care: ['closed_chamber', 'dry'] })).toBe('Print it with the chamber closed. Dry it first.');
    expect(leftOutLine({ material: 'pa-cf', name: 'PA-CF', why: ['hard_nozzle', 'wider_nozzle'], least_nozzle_mm: 0.4 })).toBe(
      'PA-CF needs a nozzle of hardened steel and a nozzle of at least 0.4 mm',
    );
  });
});
