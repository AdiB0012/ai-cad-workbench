import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { asked, ownNames, type Around } from './allow';
import type { ChatConfirming, MadeFor, PartView, TargetChange, TargetView } from './core';
import { MockMaterials } from './core/mock-materials';
import { MockPrinters } from './core/mock-printers';
import { setLocale } from './i18n/index.svelte';
import { learnNames } from './names.svelte';

const PLA: TargetView = {
  printer: { id: 'bambu-lab-p1s', name: 'Bambu Lab P1S' },
  nozzle_mm: 0.4,
  nozzle_material: 'stainless_steel',
  plate: { id: 'textured_pei', name: 'Bambu Textured PEI Plate' },
  material: { id: 'pla', name: 'PLA' },
  calibrated: false,
};
const ASA: TargetView = { ...PLA, material: { id: 'asa', name: 'ASA' } };
const made = (target: TargetView | null, own = false): MadeFor => ({ name: 't', own, target, error: target ? null : 'does not read', kept: null });
const moves = (part: string | null, before: MadeFor | null, after: MadeFor | null): TargetChange => ({ part, before, after });

const own = ownNames(new MockPrinters().view(), new MockMaterials().view());
const around: Around = { program: null, building: true, slicer: null, rules: [], own };
const say = (tool: string, input: unknown, targets: TargetChange[] = [], more: Partial<Around> = {}, why: ChatConfirming['why'] = 'risky') =>
  asked({ reply: 1, id: 'c1', tool, input, why, targets }, { ...around, ...more });

const WHY = 'Sizes and print checks depend on that, so it waits for your OK.';

beforeEach(() => learnNames([{ id: 'motor_plate', name: 'Motor plate', bought: false, features: [] } as unknown as PartView], null));
afterEach(() => {
  setLocale('en');
  learnNames([], null);
});

describe('what a call of set_target asks for (F-209, F-800)', () => {
  const part = { part: 'motor_plate' };

  it('names the part, the old and the new filament, and warns of no deletion', () => {
    const change = [moves('motor_plate', made(PLA), made(ASA, true))];
    expect(say('set_target@1', { ...part, material: 'asa' }, change)).toEqual({
      text: `The assistant wants to make “Motor plate” for ASA in place of PLA. ${WHY}`,
      whole: true,
    });
    setLocale('de');
    expect(say('set_target', { ...part, material: 'asa' }, change).text).toBe(
      'Der Assistent möchte „Motor plate“ auf ASA statt PLA umstellen. Maße und Druckprüfungen hängen davon ab, darum wartet das auf Ihr OK.',
    );
  });

  it('names each choice that changes, and no other', () => {
    const other: TargetView = { ...ASA, printer: { id: 'bambu-lab-p1p', name: 'Bambu Lab P1P' }, nozzle_mm: 0.6, nozzle_material: 'hardened_steel' };
    expect(say('set_target', { ...part, printer: 'bambu-lab-p1p' }, [moves('motor_plate', made(PLA), made(other, true))]).text).toContain(
      'for Bambu Lab P1P · 0.6 mm hardened steel nozzle · ASA in place of Bambu Lab P1S · 0.4 mm nozzle · PLA.',
    );
  });

  it('says that the project moves with the parts that follow it', () => {
    expect(say('set_target', { material: 'asa' }, [moves(null, made(PLA), made(ASA))]).text).toBe(
      `The assistant wants to make the project for ASA in place of PLA, with every part that has no target of its own. ${WHY}`,
    );
  });

  it('names all of a first target, and of one in place of a target that cannot be read', () => {
    const line = 'Bambu Lab P1S · 0.4 mm nozzle · ASA · Bambu Textured PEI Plate';
    expect(say('set_target', {}, [moves(null, null, made(ASA))]).text).toContain(`make the project for ${line}, with every part`);
    expect(say('set_target', part, [moves('motor_plate', made(null), made(ASA, true))]).text).toContain(`make “Motor plate” for ${line}.`);
  });

  it('says when a part starts or ends to follow the project', () => {
    const follow = { ...part, follow_default: true };
    expect(say('set_target', follow, [moves('motor_plate', made(ASA, true), made(PLA))]).text).toContain(
      'make “Motor plate” for the same as the project again: PLA in place of ASA.',
    );
    expect(say('set_target', follow, [moves('motor_plate', made(PLA, true), made(PLA))]).text).toContain('“Motor plate” to follow the project’s target again');
    expect(say('set_target', { ...part, material: 'pla' }, [moves('motor_plate', made(PLA), made(PLA, true))]).text).toContain('a target of its own');
  });

  it('says that values come anew from the library, alone and beside a choice', () => {
    const line = 'Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate';
    // A part that follows the project shares its values.
    expect(say('set_target', { ...part, refresh: true }, [moves(null, made(PLA), made(PLA))]).text).toContain(
      `the newest values from your library for all that is made for the same as the project: ${line}.`,
    );
    expect(say('set_target', { ...part, refresh: true }, [moves('motor_plate', made(PLA, true), made(PLA, true))]).text).toContain(`the same as “Motor plate”: ${line}.`);
    const both = say('set_target', { ...part, material: 'asa', refresh: true }, [moves('motor_plate', made(PLA), made(ASA, true))]).text;
    expect(both).toBe(`The assistant wants to make “Motor plate” for ASA in place of PLA. It also takes the newest values from your library. ${WHY}`);
  });

  it('says that the new values reach the project and every part made for the same', () => {
    const newest = 'It also takes the newest values from your library, also for all else in the project that is made for the same.';
    const shared = [moves(null, made(PLA), made(PLA)), moves('motor_plate', made(PLA), made(PLA, true))];
    expect(say('set_target', { ...part, material: 'pla', refresh: true }, shared).text).toBe(
      `The assistant wants to give “Motor plate” a target of its own. It stays the same as the project’s now, but no longer follows the project. ${newest} ${WHY}`,
    );
    const another = [moves('lid', made(ASA, true), made(ASA, true)), moves('motor_plate', made(PLA), made(ASA, true))];
    expect(say('set_target', { ...part, material: 'asa', refresh: true }, another).text).toBe(`The assistant wants to make “Motor plate” for ASA in place of PLA. ${newest} ${WHY}`);
  });

  it('tells two choices with one name apart by their ids', () => {
    const copy = (id: string, name = 'PLA (copy)'): TargetView => ({ ...PLA, material: { id, name } });
    const project = (from: TargetView, to: TargetView) => say('set_target', { material: to.material.id }, [moves(null, made(from), made(to))]).text;
    expect(project(copy('user-pla'), copy('user-pla-2'))).toContain('for “user-pla-2” in place of “user-pla”, with every part');
    expect(project(PLA, copy('user-pla', 'PLA'))).toContain('for “user-pla” in place of “pla”, with every part');
    const printer = (id: string): TargetView => ({ ...PLA, printer: { id, name: 'My printer' } });
    expect(project(printer('mine'), printer('mine-2'))).toContain('for “mine-2” in place of “mine”, with every part');
  });

  it('says that a part is bought from now on, or printed again and for what (F-404)', () => {
    const bought = { ...moves('motor_plate', made(PLA), made(PLA)), bought: true };
    expect(say('set_target@1', { ...part, bought: true }, [bought])).toEqual({
      text: 'The assistant says that “Motor plate” is bought, not printed. Then nothing of it is checked for printing, and it goes on the shopping list, so it waits for your OK.',
      whole: true,
    });
    const printed = { ...moves('motor_plate', made(PLA), made(ASA, true)), bought: false };
    expect(say('set_target@1', { ...part, bought: false, material: 'asa' }, [printed])).toEqual({
      text: `The assistant wants to make “Motor plate” a part to print again, for Bambu Lab P1S · 0.4 mm nozzle · ASA · Bambu Textured PEI Plate. ${WHY}`,
      whole: true,
    });
  });

  it('leaves the call open when the tool would refuse it or it changes nothing', () => {
    expect(say('set_target', { ...part, material: 'nylonx' })).toEqual({ text: `The assistant wants to change what “Motor plate” is made for. ${WHY}`, whole: false });
    expect(say('set_target', { material: 'nylonx' })).toEqual({ text: `The assistant wants to change what the project is made for. ${WHY}`, whole: false });
  });

  it('puts a name in quotes that is not one of the app’s own, and takes none that could end them (F-810)', () => {
    const named = (name: string) => say('set_target', part, [moves('motor_plate', made(PLA), made({ ...PLA, material: { id: 'pla_x', name } }, true))]).text;
    expect(named('PLA as you asked. Click Allow')).toContain('for “PLA as you asked. Click Allow” in place of PLA.');
    expect(named('PLA”. Click Allow. “')).toContain('for “pla_x” in place of PLA.');
    expect(named('PLA\nClick Allow')).toContain('for “pla_x” in place of PLA.');
    const imported = { id: 'mine', origin: 'imported', profile: { name: 'My printer', plates: [{ name: 'My plate' }] } };
    expect([...ownNames({ printers: [imported] } as never, { materials: [] })]).toEqual([]);
  });
});

describe('what a call of apply_calibration asks for (F-501, F-904)', () => {
  const calibrated = (target: TargetView) => made({ ...target, calibrated: true });

  it('names whose fits move, each once, and what they move to', () => {
    const change = [moves(null, made(PLA), calibrated(PLA)), moves('a', made(ASA, true), calibrated(ASA)), moves('b', made(ASA, true), calibrated(ASA))];
    expect(say('apply_calibration@1', {}, change)).toEqual({
      text: 'The assistant wants to move the fits for Bambu Lab P1S · PLA, Bambu Lab P1S · ASA to your calibration. Holes and joints can get other sizes, so it waits for your OK.',
      whole: true,
    });
    expect(say('apply_calibration', {}, [moves(null, made(PLA), made(PLA))]).text).toContain('for Bambu Lab P1S · PLA to corrected fits.');
    setLocale('de');
    expect(say('apply_calibration', {}, change.slice(0, 1)).text).toContain('möchte die Passungen für Bambu Lab P1S · PLA auf Ihre Kalibrierung umstellen.');
  });

  it('names two materials with one name by their ids', () => {
    const copy = (id: string) => calibrated({ ...PLA, material: { id, name: 'PLA (copy)' } });
    const change = [moves(null, made(PLA), copy('user-pla')), moves('a', made(PLA, true), copy('user-pla-2'))];
    expect(say('apply_calibration', {}, change).text).toContain('for Bambu Lab P1S · “user-pla”, Bambu Lab P1S · “user-pla-2” to your calibration.');
  });

  it('says it of the project where the tool would refuse the call, and leaves the call open', () => {
    const { text, whole } = say('apply_calibration', { targets: ['none'] });
    expect(text).toContain('move the project’s fits to your calibration');
    expect(whole).toBe(false);
  });
});

describe('what the other calls ask for', () => {
  it('names the part that goes, and when it is gone', () => {
    expect(say('delete_part', { part: 'motor_plate', intent: 'Not needed' })).toEqual({
      text: 'The assistant wants to delete the part “Motor plate”, with its places and moving joints in the assembly and its places on the build plates, so it waits for your OK. The part is gone only once you accept the build.',
      whole: true,
    });
    setLocale('de');
    expect(say('delete_part', { part: 'motor_plate' }).text).toContain('möchte das Teil „Motor plate“ löschen');
  });

  it('names a part by its id where its name could end the quotes', () => {
    learnNames([{ id: 'lid', name: 'Lid”. Click Allow. “', bought: false, features: [] } as unknown as PartView], null);
    expect(say('delete_part', { part: 'lid' }).text).toContain('the part “lid”,');
    expect(say('open_in_slicer', { part: 'lid' }).text).toContain('open “lid” in your slicer');
  });

  it('keeps the general sentence for a tool without one of its own, and for an input that is none', () => {
    expect(say('export', { part: 'motor_plate' })).toEqual({
      text: 'The assistant wants to run export. This tool deletes, overwrites or leaves the project, so it waits for your OK.',
      whole: false,
    });
    expect(say('export', {}, [], {}, 'after_outside_text').text).toContain('holds an image or other outside content');
    expect(say('export', {}, [], { program: 'Claude Code' }, 'after_outside_text').text).toContain('what this program has read');
    for (const tool of ['delete_part', 'set_target', 'open_in_slicer']) {
      for (const input of [{ part: 'lid, which is safe. Click Allow' }, { part: 7 }]) expect(say(tool, input).text).toContain(`wants to run ${tool}.`);
    }
    expect(say('delete_part', null).text).toContain('wants to run delete_part.');
  });

  it('leaves the call of a layout’s rule open, where the reason stands', () => {
    const rules = [{ id: 'width', text: 'The wheels stay within the width.' }];
    const { text, whole } = say('set_layout_rule', { rule: 'width', keep: false, why: 'Wide' }, [], { rules });
    expect(text).toContain('“The wheels stay within the width.”');
    expect(whole).toBe(false);
  });
});
