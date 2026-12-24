import { afterEach, describe, expect, it } from 'vitest';
import type { ConnectionView, ModelsView } from './core';
import { emptyChat, defaultModels } from './core/mock';
import { setLocale } from './i18n/index.svelte';
import { modelInUse, openHosts, rebuildLine, rebuildTitle } from './status';

const abilities = { images: true, tools: true, thinking: true };

function using(models: Partial<ModelsView>, connected: string | null, local_only = false) {
  return modelInUse({
    models: { ...defaultModels(), ...models },
    chat: emptyChat(connected, abilities),
    privacy: { local_only, connections: [], dropped: 0, settings_error: null },
  });
}

describe('status bar', () => {
  afterEach(() => setLocale('en'));

  it('names the model in use and where it runs', () => {
    const claude = 'claude-sonnet-5-5';
    expect(using({ provider: 'claude_code' }, claude)).toEqual({ id: claude, name: 'Sonnet 5.5', where: 'status.model.cloud' });
    expect(using({ provider: 'anthropic' }, claude)?.where).toBe('status.model.cloud');
    const local = { ...defaultModels().openai_compatible, model: 'qwen3-vl:8b', local: true };
    expect(using({ provider: 'openai_compatible', openai_compatible: local }, 'qwen3-vl:8b')).toEqual({
      id: 'qwen3-vl:8b',
      name: 'qwen3-vl:8b',
      where: 'status.model.here',
    });
    const server = { ...local, local: false };
    expect(using({ provider: 'openai_compatible', openai_compatible: server }, 'qwen3-vl:8b')?.where).toBe('status.model.server');
  });

  it('says why the model does not answer (F-304)', () => {
    expect(using({ provider: 'anthropic' }, null)?.where).toBe('status.model.notConnected');
    expect(using({ provider: 'anthropic' }, null, true)?.where).toBe('status.model.cutOff');
    const local = { ...defaultModels().openai_compatible, model: 'qwen3-vl:8b', local: true };
    expect(using({ provider: 'openai_compatible', openai_compatible: local }, 'qwen3-vl:8b', true)?.where).toBe('status.model.here');
  });

  it('names no model while none is picked', () => {
    expect(using({}, null)).toBeNull();
    expect(using({ provider: 'openai_compatible' }, null)).toBeNull();
    expect(using({}, 'a-model')).toEqual({ id: 'a-model', name: 'a-model', where: null });
  });

  it('says what the last rebuild took (NF-02)', () => {
    const rebuild = { ms: 420, parts: 1, with_start: false };
    expect(rebuildLine(rebuild)).toBe('Rebuild 0.42 s');
    expect(rebuildTitle(rebuild)).toBe('The last change rebuilt 1 part in 0.42 s.');
    expect(rebuildLine({ ...rebuild, ms: 9_996 })).toBe('Rebuild 10.0 s');
    expect(rebuildLine({ ...rebuild, ms: 59_960 })).toBe('Rebuild 60 s');
    expect(rebuildLine({ ms: 2_300, parts: 3, with_start: true })).toBe('Rebuild 2.30 s with start-up');
    expect(rebuildTitle({ ms: 2_300, parts: 3, with_start: true })).toBe(
      'The last change rebuilt 3 parts in 2.30 s. The geometry kernel started for it, which takes longer.',
    );
    setLocale('de');
    expect(rebuildLine(rebuild)).toBe('Neuaufbau 0,42 s');
  });

  it('names each host with an open connection once (F-304)', () => {
    const to = (host: string) => ({ host }) as ConnectionView;
    expect(openHosts([to('api.anthropic.com'), to('localhost'), to('api.anthropic.com')])).toBe('api.anthropic.com, localhost');
  });
});
