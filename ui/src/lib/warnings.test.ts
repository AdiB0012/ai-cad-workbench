import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { LayoutView, PartChecks, PartView, ToolWarning } from './core/types';
import { setLocale } from './i18n/index.svelte';
import { learnNames } from './names.svelte';
import { type Shown, warningNote, warningNotes } from './warnings';

const NOTHING: Shown = { checks: [], parts: [], layout: null };

/** Every warning an edit can answer with (Appendix A, 2.2). */
const CODES = [
  'FIT_UNCALIBRATED',
  'CORRECTION_WAITS',
  'COMPONENT_UNMEASURED',
  'COMPONENT_OUTDATED',
  'LOFT_SWINGS',
  'CUTS_NOTHING',
  'TRAILING_EDGE_THIN',
  'GEAR_UNDERCUT',
  'GEAR_CONTACT_LOW',
  'ORIENTATION_LOST',
  'REF_MOVED',
  'REF_CHECK_SKIPPED',
  'AS_MODELED',
  'ALIAS_REMOVED',
  'DOES_NOT_FIT',
  'MOVED_INTO_THE_WAY',
  'SLICER_NOT_OPENED',
  'MEASURE_MISSING',
  'MEASURE_INVALID',
  'CHANGE_DROPPED',
  'KEPT_BROKEN',
  'JOINTS_OPEN',
  'TEXT_NOT_MIRRORED',
  'COMPONENT_NOT_MIRRORED',
  'JOINTS_NOT_MIRRORED',
  'JOINT_LEFT_OUT',
  'JOINT_PLACED_ANEW',
  'JOINT_CHANGED',
  'FEATURE_LEFT_OUT',
  'NUMBER_LEFT_OUT',
  'PIECE_TOO_BIG',
  'VEHICLE_SIZE',
  'SCALED_SIZE',
  'LAYOUT_RULE',
  'SLOT_SIZES',
  'SLOT_SIZES_WAIT',
  'SLOT_SIZE_KEPT',
  'SLOT_SIZE_UNKNOWN',
  'SLOT_BROUGHT',
  'SLOT_TWICE',
  'VERSION_NOT_KEPT',
  'SWAP_HOLE_OFF',
  'SWAP_HOLE_NARROW',
  'SWAP_HOLE_SHALLOW',
  'SWAP_ONE_SCREW',
  'SWAP_NO_SCREW',
  'SWAP_IN_THE_WAY',
  'SWAP_TIGHT',
  'SWAP_HITS',
  'SWAP_KEEPS_FREE',
  'SWAP_NO_ROOM',
  'SWAP_EDGE',
  'SWAP_SCREW_LONG',
  'SWAP_SHAFT_SHORT',
  'SWAP_LENGTH',
  'SWAP_MEASURE',
  'SWAP_RESET',
  'SWAP_KEPT',
  'SWAP_NOT_REMADE',
  'SWAP_UNCHECKED',
  'LATER_CODE',
];

const warning = (code: string, more: Partial<ToolWarning> = {}): ToolWarning => ({
  code,
  part: 'cover',
  feature: 'screw_hole',
  reference: 'floor.end',
  message: 'fit "screw_hole" uses the default table (F-501)',
  ...more,
});

beforeEach(() => learnNames([{ id: 'cover', name: 'Front cover', features: [{ id: 'screw_hole', name: 'M3 hole' }] }] as unknown as PartView[], null));
afterEach(() => {
  setLocale('en');
  learnNames([], null);
});

describe('the notes of an edit (F-900, ACW-216)', () => {
  it('say each code in words, in both languages', () => {
    for (const locale of ['en', 'de'] as const) {
      setLocale(locale);
      for (const code of CODES) {
        const note = warningNote(warning(code), NOTHING);
        for (const text of [note.label, note.text]) {
          expect(text, code).not.toMatch(/[A-Z]+_[A-Z]+|"|[{}]|F-\d/);
          expect(text, code).not.toBe('');
        }
        expect(note.said).toBe('fit "screw_hole" uses the default table (F-501)');
      }
    }
  });

  it('tell a note, which leaves the part as it is, from a warning', () => {
    expect(warningNote(warning('FIT_UNCALIBRATED'), NOTHING)).toMatchObject({ tone: 'note', label: 'Default fits' });
    expect(warningNote(warning('CORRECTION_WAITS'), NOTHING)).toMatchObject({ tone: 'note', label: 'Correction not in use' });
    expect(warningNote(warning('LOFT_SWINGS'), NOTHING)).toMatchObject({ tone: 'warn', label: 'Bulging loft' });
    expect(warningNote(warning('CUTS_NOTHING'), NOTHING)).toMatchObject({ tone: 'warn', label: 'Cut without effect' });
    // A later version's own words, with the names.
    expect(warningNote(warning('LATER_CODE'), NOTHING)).toMatchObject({ tone: 'warn', text: 'Fit M3 hole uses the default table.' });
  });

  it('name a rule of the layout by its sentence', () => {
    const rules = [{ id: 'width', text: 'The wheels stay within the width of the car.', miss: null, left: null }];
    const note = warningNote({ code: 'LAYOUT_RULE', reference: 'width' }, { ...NOTHING, layout: { name: 'RC car', slots: [], rules, sources: [] } });
    expect(note).toMatchObject({ tone: 'warn', label: 'Rule of the layout', text: 'No longer holds: The wheels stay within the width of the car.' });
  });

  it('name a place of the layout as the project does, and the part that fills it', () => {
    const slots = [{ id: 'floor.end', name: 'Bevel gears' }] as unknown as LayoutView['slots'];
    const layout: LayoutView = { name: 'RC car', slots, rules: [], sources: [] };
    const text = (code: string) => warningNote(warning(code), { ...NOTHING, layout }).text;
    expect(text('SLOT_SIZES')).toContain(': Bevel gears.');
    expect(text('SLOT_BROUGHT')).toBe('Front cover brings the component for this place along: Bevel gears. The one that stood there by itself was taken out.');
    expect(text('SLOT_TWICE')).toContain('Bevel gears. Another one still stands there');
    // The sizes and the exchange are what the user asked for; the rest is theirs to look at.
    const tones = ['SLOT_SIZES', 'SLOT_BROUGHT', 'SLOT_SIZES_WAIT', 'SLOT_SIZE_KEPT', 'SLOT_SIZE_UNKNOWN', 'SLOT_TWICE'].map((code) => warningNote(warning(code), NOTHING).tone);
    expect(tones).toEqual(['note', 'note', 'warn', 'warn', 'warn', 'warn']);
  });

  it('say of a joint between two pieces that it sits on their cut, not what the core calls that face', () => {
    const moved = warningNote(warning('REF_MOVED', { reference: 'cut_piece[cut_1].face' }), NOTHING);
    expect(moved.text).toMatch(/^M3 hole sits on the face where Front cover was cut/);
    expect(warningNote(warning('REF_MOVED'), NOTHING).text).toContain('uses floor.end');
  });

  it('use the words of the row in the Checks tab', () => {
    const checks = [{ part: 'cover', fits: null, waiting_corrections: [], components: [{ component: 'servo', name: 'Hitec HS-422', features: ['screw_hole'], unmeasured: [{ size: 'shaft', basis: 'maker' }], outdated: false }] }];
    const note = warningNote(warning('COMPONENT_UNMEASURED'), { ...NOTHING, checks: checks as unknown as PartChecks[] });
    expect(note).toMatchObject({ tone: 'note', label: 'Hitec HS-422' });
    expect(note.text).toContain('shaft');
  });

  it('say the same once, however many features share it', () => {
    expect(warningNotes([warning('FIT_UNCALIBRATED'), warning('FIT_UNCALIBRATED', { feature: 'other' })], NOTHING)).toHaveLength(1);
    expect(warningNotes([warning('CORRECTION_WAITS'), warning('CORRECTION_WAITS', { feature: 'other' })], NOTHING)).toHaveLength(2);
  });
});
