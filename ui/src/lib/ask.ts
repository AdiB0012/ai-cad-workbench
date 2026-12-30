// When the assistant can be asked about something the app found: a print that
// went wrong (F-907), or what a swapped component left (F-405). Such a
// question goes to the app's own model, with what the app says about it.
import type { CoreState } from './core-state.svelte';
import type { MessageKey } from './i18n/index.svelte';

/** Why the assistant cannot be asked now, or `null`. */
export function whyNotAsk(core: CoreState): MessageKey | null {
  if (core.chat.model === null) return 'ask.whyNoModel';
  // F-310: what the user says now goes to the program, and what the app says with it.
  if (core.chat.program !== null) return 'ask.whyProgram';
  return core.pending === 0 && core.pendingChange === null && core.chat.turn === null ? null : 'ask.whyBusy';
}
