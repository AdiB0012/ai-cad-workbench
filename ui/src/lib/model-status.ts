// What the model menu and the settings say about a way to reach a model
// (F-300, F-313): whether the user's Claude Code is there and signed in,
// and what the OpenAI-compatible server offered. Both read the core's
// models slice; neither decides anything.
import type { ModelsView } from './core';
import type { MessageKey } from './i18n/index.svelte';

/** One line on a provider's state: a message, its values, the core's own words, and whether it needs the user. */
export interface StatusLine {
  key: MessageKey;
  params?: Record<string, string>;
  detail?: string;
  bad?: boolean;
}

/** Whether Claude Code is on this computer, asked and signed in (F-313). */
export function planStatus(models: ModelsView): StatusLine {
  const plan = models.claude_code;
  if (!plan.found) return { key: 'model.plan.missing', bad: true };
  if (plan.error?.code === 'local_only') return { key: 'model.plan.localOnly' };
  if (plan.error) return { key: 'model.plan.failed', detail: plan.error.detail, bad: true };
  if (plan.version === null) return { key: 'model.plan.unchecked' };
  // "2.1.353 (Claude Code)" names itself; the message names it already.
  const version = plan.version.split(' ')[0] || plan.version;
  if (plan.signed_in === false) return { key: 'model.plan.signedOut', params: { version }, bad: true };
  if (plan.signed_in === null) return { key: 'model.plan.unknown', params: { version } };
  return { key: 'model.plan.ready', params: { version } };
}

/** `address` without the slashes at its end, as the core keeps a server's address. */
export function trimmedAddress(address: string): string {
  return address.trim().replace(/\/+$/, '');
}

/** The models the server at `address` offered when last asked; none when it was not asked. */
export function foundAt(models: ModelsView, address: string): string[] {
  const found = models.openai_compatible.found;
  return found && found.base_url === trimmedAddress(address) ? found.models : [];
}

/** What the server at `address` offered when last asked, or that it was not asked yet. */
export function serverStatus(models: ModelsView, address: string): StatusLine {
  const found = models.openai_compatible.found;
  const shown = trimmedAddress(address);
  const params = { address: shown };
  if (!found || found.base_url !== shown) return { key: 'model.local.unasked', params };
  if (found.error) return { key: 'model.local.failed', params, detail: found.error.detail, bad: true };
  if (found.models.length === 0) return { key: 'model.local.none', params, bad: true };
  return { key: 'model.local.found', params };
}
