import { describe, expect, it } from 'vitest';
import { createMockCore } from './core/mock';
import { MOCK_FILES } from './core/mock-imports';
import { CoreState } from './core-state.svelte';
import { printGroups } from './print-prep';
import { fileName, instead, isMade, isReference, keptFiles, notMadeTitle, originText, ownParts, sizeText } from './references';

async function traced(): Promise<CoreState> {
  const core = new CoreState(createMockCore());
  await core.start();
  await core.run('project_open', { folder: '/projects/traced' });
  return core;
}

describe('the files the user brought in (F-700, F-709)', () => {
  it('have their size and their origin in words', () => {
    expect(sizeText([37, 37.04, 68.44])).toBe('37 × 37 × 68.4 mm');
    expect(originText({ source: 'The maker', license: 'CC BY 4.0' })).toBe('The maker · CC BY 4.0');
    expect(originText({ source: null, license: 'CC BY 4.0' })).toBe('CC BY 4.0');
    expect(originText({ source: null, license: null })).toBe('No source and no license stated');
  });

  it('are named by what the user called them, and those that stay here are known by part', async () => {
    const core = await traced();
    expect(fileName(core, MOCK_FILES.motor.file)).toBe('motor.step');
    expect(fileName(core, 'nothing.step')).toBeNull();
    expect(keptFiles(core, 'motor_mount').map(({ name }) => name)).toEqual(['motor.step']);
    // The side view may be passed on, and is in no part.
    expect(keptFiles(core, 'spur_gear')).toEqual([]);
  });

  it('make a part to design around when it holds nothing else, which nobody prints, weighs or plans (F-704)', async () => {
    const core = await traced();
    const bring = [
      { tool: 'create_part', input: { part: 'wheel' } },
      { tool: 'keep_reference', input: { file: MOCK_FILES.wheel.file, name: 'wheel.stl', bytes: MOCK_FILES.wheel.bytes, may_share: true } },
      { tool: 'add_import', input: { part: 'wheel', id: 'tyre', intent: 'To design around', file: MOCK_FILES.wheel.file, on: { plane: 'XZ' } } },
    ];
    expect((await core.editAll(bring, 'Import'))?.ok).toBe(true);
    const wheel = core.parts.find((part) => part.id === 'wheel')!;
    expect([isReference(wheel), isMade(wheel), instead(wheel), notMadeTitle(wheel)]).toEqual([true, false, 'reference.part', 'reference.partTitle']);
    expect(ownParts(core).map(({ id }) => id)).not.toContain('wheel');
    expect(printGroups(core.parts).flatMap(({ parts }) => parts.map(({ id }) => id))).not.toContain('wheel');
    expect(core.analysis.parts.map(({ part }) => part)).not.toContain('wheel');
    expect(core.shopping.printed.map(({ part }) => part)).not.toContain('wheel');
    expect(core.buildPlates.parts.map(({ part }) => part)).not.toContain('wheel');
    // The motor stands beside a mount that is printed.
    expect(isReference(core.parts.find((part) => part.id === 'motor_mount')!)).toBe(false);
    // A file that is missing says that instead, and a suppressed feature counts for nothing.
    expect(instead({ ...wheel, lifecycle: { ...wheel.lifecycle, failed: true } })).toBeNull();
    const [tyre] = wheel.features;
    expect(isReference({ features: [tyre!, { ...tyre!, id: 'rim', kind: 'sketch', suppressed: true }] })).toBe(true);
    expect(isReference({ features: [{ ...tyre!, suppressed: true }] })).toBe(false);
  });

  it('say that a component standing in the project by itself is bought (F-404)', async () => {
    const core = await traced();
    const [mount] = core.parts;
    expect([isMade(mount!), instead(mount!)]).toEqual([true, null]);
    const battery = { ...mount!, id: 'battery', bought: true };
    expect([isMade(battery), instead(battery), notMadeTitle(battery)]).toEqual([false, 'reference.bought', 'reference.boughtTitle']);
    expect(printGroups([mount!, battery]).flatMap(({ parts }) => parts.map(({ id }) => id))).toEqual([mount!.id]);
  });
});
