import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { PartView, ToolError, Why } from './core/types';
import { broke, REFUSED } from './failure';
import { setLocale } from './i18n/index.svelte';
import en from './i18n/en.json';
import { learnNames } from './names.svelte';
import { plainMessage, reasonText, refusalText, whyText } from './refusal';

const refusal = (more: Partial<ToolError>): ToolError => ({ code: 'INVALID_INPUT', message: '', fixes: [], ...more });

beforeEach(() => {
  const features = [{ id: 'rib_outline', name: 'Rib outline' }, { id: 'screw_holes', name: 'M3 holes' }];
  learnNames([{ id: 'cover', name: 'Front cover', features }] as unknown as PartView[], null);
});
afterEach(() => {
  setLocale('en');
  learnNames([], null);
});

describe('a refused edit in plain words (F-107, ACW-216)', () => {
  it('names the place, then says what is wrong with the value', () => {
    const error = refusal({
      message: 'part "cover", feature "rib_outline", entities[0].rect.width: "rib_t" is 0 mm; it must be above zero',
      part: 'cover',
      feature: 'rib_outline',
      field: 'entities[0].rect.width',
      bare: '"rib_t" is 0 mm; it must be above zero',
      why: { kind: 'not_above_zero', value: '0' },
    });
    expect(refusalText(error)).toBe('Refused: Front cover · Rib outline · Width. It must be above zero, not 0 mm.');
    setLocale('de');
    expect(refusalText(error)).toBe('Abgelehnt: Front cover · Rib outline · Breite. Der Wert muss größer als null sein, nicht 0 mm.');
  });

  it('has a sentence for every reason, without a hole in it, in both languages', () => {
    const reasons: Why[] = [
      { kind: 'not_above_zero', value: '-1.25' },
      { kind: 'not_a_turn', value: '400' },
      { kind: 'not_a_count', value: '2.5' },
      { kind: 'not_sides', least: 3, most: 100 },
      { kind: 'radius_too_large', largest: '20' },
      { kind: 'lock_too_large', largest: '47.3' },
      { kind: 'lock_too_small', smallest: '1' },
      { kind: 'angle_out_of_range', least: '-25', most: '35' },
      ...(['camber', 'toe', 'caster', 'kingpin_angle'] as const).map((angle) => ({ kind: 'leans_too_far' as const, angle, least: '-5', most: '5' })),
      { kind: 'no_steering' },
      { kind: 'wrong_unit', needs: 'length' },
      { kind: 'wrong_unit', needs: 'angle' },
      { kind: 'wrong_unit', needs: 'number' },
      { kind: 'no_parameter', name: 'plate_l' },
      { kind: 'taken', name: 'plate_l' },
      { kind: 'upstream', name: 'plate_l' },
      { kind: 'loop', names: ['a', 'b', 'a'] },
      { kind: 'not_a_choice', choices: ['add', 'cut'] },
      { kind: 'bad_arguments', function: 'min' },
      { kind: 'plate_full', plate: 2 },
      { kind: 'plate_locked', plate: 2 },
      { kind: 'nothing_there', along: 'X', at: '-80.5', detail: '4.8' },
      { kind: 'no_underside', along: 'X', at: '80', level: '12' },
      { kind: 'too_tight', along: 'Y', at: '80', wall: '1.6', detail: '4.8' },
      { kind: 'fits_no_plate' },
      { kind: 'follows', original: 'cover' },
      { kind: 'has_image', image: 'cover' },
      { kind: 'both_sides', first: 'cover', second: 'cover_2' },
      { kind: 'still_mirrored', place: 'cover_2', other: 'cover' },
      { kind: 'mirrored_across', place: 'cover_2' },
      { kind: 'lies_with', other: 'cover' },
      { kind: 'not_a_profile' },
      ...(['side', 'top', 'front'] as const).map((needs) => ({ kind: 'other_view' as const, needs })),
      { kind: 'turns_round', first: 3, second: 4 },
      { kind: 'not_from_the_middle' },
      ...(['top', 'bottom', 'side', 'other_side', 'front'] as const).map((edge) => ({ kind: 'no_line' as const, edge })),
      { kind: 'several_lines', edge: 'top', lines: 'upper_edge, upper_edge_2' },
      { kind: 'no_shared_stretch' },
      { kind: 'lines_too_close', along: 'X', at: '4.5', least: '3.6' },
      { kind: 'same_side', first: 'side_edge', second: 'other_side' },
      { kind: 'section_beyond', section: 'skin_cockpit' },
      { kind: 'piece_of', whole: 'cover' },
      { kind: 'in_pieces', pieces: ['cover_1', 'cover_2'] },
      { kind: 'fits_whole' },
      { kind: 'no_cut' },
      { kind: 'cut_misses' },
      { kind: 'cut_loose' },
      { kind: 'cuts_no_more', piece: 'cover_1' },
      { kind: 'not_readable' },
      { kind: 'mixed_units' },
      { kind: 'no_number' },
    ];
    for (const locale of ['en', 'de'] as const) {
      setLocale(locale);
      for (const why of reasons) expect(whyText(why), why.kind).toMatch(/^[^{}"]+\.$/);
    }
    expect(whyText(reasons[0]!)).toContain('nicht -1,25 mm');
    setLocale('en');
    expect(whyText({ kind: 'loop', names: ['a', 'b', 'a'] })).toContain('a → b → a');
  });

  it('keeps the core’s own sentence for the rest, with names and without requirement numbers', () => {
    expect(plainMessage('"screw_holes" uses it, so it cannot go (F-102, AD-06)', 'cover')).toBe('M3 holes uses it, so it cannot go.');
    expect(plainMessage('screw_holes comes later than screw_holes.wall', 'cover')).toBe('M3 holes comes later than screw_holes.wall.');
    expect(plainMessage('rib_outline uses base', 'cover')).toBe('Rib outline uses base.');
    expect(plainMessage('at_mm takes two numbers')).toBe('at_mm takes two numbers.');
    // A parameter goes by the name the user gave it.
    expect(plainMessage('"plate_l" is used', 'cover')).toBe('"plate_l" is used.');
    const error = refusal({ message: 'part "cover": too long', bare: 'too long', part: 'cover' });
    expect(reasonText(error)).toBe('Too long.');
    expect(refusalText(error)).toBe('Refused: Front cover. Too long.');
    expect(refusalText(refusal({ message: 'the name "x" is taken' }))).toBe('Refused: The name "x" is taken.');
  });

  it('names the field of a skeleton element, which is of no part, and none where the form holds one', () => {
    const why: Why = { kind: 'no_parameter', name: 'wb' };
    const element = refusal({ tool: 'set_skeleton@1', field: 'point_mm[1]', message: 'there is no parameter named "wb"', why });
    expect(refusalText(element)).toBe('Refused: At Y. There is no parameter wb.');
    const place = refusal({ tool: 'place_part@1', part: 'cover', field: 'offset_mm[1]', message: 'there is no parameter named "wb"', why });
    expect(refusalText(place)).toBe('Refused: Front cover · Offset Y. There is no parameter wb.');
    const parameter = refusal({ tool: 'set_parameter@1', field: 'value', message: 'there is no parameter named "wb"', why });
    expect(refusalText(parameter)).toBe('Refused: There is no parameter wb.');
  });

  it('says what a failure of the kernel or a lost face means, as guided recovery does', () => {
    const lost = refusal({ code: 'REF_NOT_FOUND', message: 'no face "rib.end"', part: 'cover', feature: 'screw_holes', reference: 'rib.end' });
    expect(refusalText(lost)).toContain('M3 holes');
    expect(refusalText(lost)).toMatch(/Looked for: rib\.end\.$/);
    const used = refusal({ tool: 'delete_feature@1', message: 'no feature "rib" in this part', part: 'cover', feature: 'screw_holes', field: 'profile' });
    expect(refusalText(used)).toBe('Refused: Front cover · M3 holes still uses it. Change or delete that first.');
    const kernel = refusal({ code: 'KERNEL_FAILED', message: 'BRep_API: command not done', part: 'cover', feature: 'screw_holes' });
    expect(refusalText(kernel)).not.toContain('BRep');
  });
});

describe('which failures offer a problem report (F-121)', () => {
  it('leaves out what the app refuses, such as a message over the budget', () => {
    expect(broke('budget_reached')).toBe(false);
    expect(broke('edit_refused')).toBe(false);
    expect(broke('model_unreachable')).toBe(true);
    // One nobody listed offers it.
    expect(broke('something_new')).toBe(true);
  });

  it('lists only failures the window has words for, each once', () => {
    expect(new Set(REFUSED).size).toBe(REFUSED.length);
    for (const code of REFUSED) expect(en, code).toHaveProperty([`failure.${code}`]);
  });
});
