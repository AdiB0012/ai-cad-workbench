import { afterEach, describe, expect, it } from 'vitest';
import type { FixesView, PartMesh, PreviewView } from './core';
import { setLocale, t } from './i18n/index.svelte';
import { turnWait } from './turn-wait';

type Known = Parameters<typeof turnWait>[0];

const mesh = (part: string, state: PartMesh['state']): PartMesh => ({ part, state, bodies: [], error: null });
const idle: Known = { telling: 'sent', meshes: [mesh('base', 'ready')], pendingChange: null, fixes: null, optimize: null };

describe('what a message waits for (NF-05)', () => {
  afterEach(() => setLocale('en'));

  it('says nothing when nothing waits', () => {
    expect(turnWait({ ...idle, meshes: [mesh('base', 'building')], telling: null }, t)).toBeNull();
  });

  it('names the part the core rebuilds, the model before the preview', () => {
    const pendingChange = { meshes: [mesh('lid', 'building')] } as unknown as PreviewView;
    const meshes = [mesh('base', 'ready'), mesh('watering_can', 'building'), mesh('spout', 'building')];
    expect(turnWait({ ...idle, meshes, pendingChange }, t)).toBe('Waiting until Watering can is rebuilt…');
    expect(turnWait({ ...idle, pendingChange }, t)).toBe('Waiting until Lid is rebuilt…');
    // The command before it waits for the same rebuild.
    expect(turnWait({ ...idle, telling: 'queued', meshes }, t)).toBe('Waiting until Watering can is rebuilt…');
  });

  it('names the command before it, the search for fixes, or neither', () => {
    const fixes = { searching: true } as FixesView;
    expect(turnWait({ ...idle, telling: 'queued', fixes }, t)).toBe('Waiting until your last step is done…');
    expect(turnWait({ ...idle, fixes }, t)).toBe('Waiting for the search for fixes…');
    expect(turnWait(idle, t)).toBe('Waiting until the app has finished what it is doing…');
    setLocale('de');
    expect(turnWait({ ...idle, telling: 'queued' }, t)).toBe('Wartet, bis Ihr letzter Schritt fertig ist…');
  });
});
