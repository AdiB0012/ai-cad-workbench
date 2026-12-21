import { describe, expect, it } from 'vitest';
import { MockMaterials } from './mock-materials';

// The mocked core's materials mirror crates/acw-rules: an added material
// builds with the fit tables of the built-in material it was copied from
// (owner decision on ACW-54).
describe('MockMaterials', () => {
  const fitOf = (m: MockMaterials, id: string) => m.view().materials.find((v) => v.id === id)?.fit_material;

  it('names the built-in material an added one builds with, through copies and edits', () => {
    const m = new MockMaterials();
    expect(fitOf(m, 'asa')).toBeNull();

    const copy = m.add('asa', 'ASA (copy)');
    expect(copy).toBe('user-asa-copy');
    expect(fitOf(m, 'user-asa-copy')).toBe('asa');

    const again = m.add('user-asa-copy', 'ASA (copy) (copy)');
    expect(fitOf(m, again as string)).toBe('asa');

    const values = m.view().materials.find((v) => v.id === 'user-asa-copy')!.values!;
    expect(m.save('user-asa-copy', { ...values, based_on: 'Own blend' })).toBeNull();
    expect(fitOf(m, 'user-asa-copy')).toBe('asa');

    // An edit of a built-in material keeps its own fit tables.
    const pla = m.view().materials.find((v) => v.id === 'pla')!.values!;
    expect(m.save('pla', { ...pla, density_g_per_cm3: 1.3 })).toBeNull();
    expect(fitOf(m, 'pla')).toBeNull();
    expect(fitOf(m, m.add('pla', 'Dense PLA') as string)).toBe('pla');
  });
});
