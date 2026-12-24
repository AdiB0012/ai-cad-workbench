// What the status bar says about the model in use, the last rebuild and the
// connections under way (spec section 7, F-304, NF-02).
import type { ConnectionView, RebuildView } from './core';
import type { CoreState } from './core-state.svelte';
import { locale, t, type MessageKey } from './i18n/index.svelte';
import { cutOff, modelLabel } from './project-actions';

export interface ModelInUse {
  id: string;
  name: string;
  /** Where it runs, or why it does not answer now; `null` when the app cannot tell. */
  where: MessageKey | null;
}

/** The model the assistant talks to, or `null` while none is picked. */
export function modelInUse({ models, chat, privacy }: Pick<CoreState, 'models' | 'chat' | 'privacy'>): ModelInUse | null {
  const { provider } = models;
  if (provider === null) return chat.model === null ? null : { id: chat.model, name: modelLabel(models, chat.model), where: null };
  const id = models[provider].model;
  if (id === '') return null;
  const place = (): MessageKey => {
    if (cutOff(models, provider, privacy.local_only)) return 'status.model.cutOff';
    if (chat.model === null) return 'status.model.notConnected';
    if (provider !== 'openai_compatible') return 'status.model.cloud';
    return models.openai_compatible.local ? 'status.model.here' : 'status.model.server';
  };
  return { id, name: modelLabel(models, id), where: place() };
}

/** Seconds as people read them: hundredths below ten seconds, whole ones from a minute on. */
function seconds(ms: number): string {
  const digits = ms < 9_995 ? 2 : ms < 59_950 ? 1 : 0;
  return new Intl.NumberFormat(locale(), { minimumFractionDigits: digits, maximumFractionDigits: digits }).format(ms / 1000);
}

/** What the last rebuild took, such as "Rebuild 0.42 s" (NF-02). */
export function rebuildLine(rebuild: RebuildView): string {
  return t(rebuild.with_start ? 'status.rebuildStart' : 'status.rebuild', { seconds: seconds(rebuild.ms) });
}

export function rebuildTitle(rebuild: RebuildView): string {
  const about = t(rebuild.parts === 1 ? 'status.rebuildPart' : 'status.rebuildParts', {
    count: rebuild.parts,
    seconds: seconds(rebuild.ms),
  });
  return rebuild.with_start ? `${about} ${t('status.rebuildStarted')}` : about;
}

/** The hosts `connections` go to, each once. */
export function openHosts(connections: readonly ConnectionView[]): string {
  return [...new Set(connections.map((c) => c.host))].join(', ');
}
