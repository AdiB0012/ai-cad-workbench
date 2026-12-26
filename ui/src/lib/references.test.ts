import { describe, expect, it } from 'vitest';
import { createMockCore } from './core/mock';
import { MOCK_FILES } from './core/mock-imports';
import { CoreState } from './core-state.svelte';
import { fileName, keptFiles, originText, sizeText } from './references';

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
});
