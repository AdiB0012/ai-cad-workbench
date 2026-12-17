import { describe, expect, it } from 'vitest';
import { MOCK_APP_INFO, createMockCore } from './mock';
import type { CommandName } from './types';

describe('mocked core', () => {
  it('answers app_info and records the call', async () => {
    const core = createMockCore();
    await expect(core.invoke('app_info')).resolves.toEqual(MOCK_APP_INFO);
    expect(core.calls).toEqual([{ command: 'app_info', args: {} }]);
  });

  it('keeps the first ready time, like the core', async () => {
    let clock = 812.4;
    const core = createMockCore(undefined, () => clock);
    await expect(core.invoke('ui_ready')).resolves.toBe(812);
    clock = 2000;
    await expect(core.invoke('ui_ready')).resolves.toBe(812);
    await expect(core.invoke('app_info')).resolves.toMatchObject({ start_ms: 812 });
  });

  it('refuses a command it does not know', async () => {
    const core = createMockCore();
    await expect(core.invoke('delete_everything' as CommandName)).rejects.toThrow('not found');
  });
});
