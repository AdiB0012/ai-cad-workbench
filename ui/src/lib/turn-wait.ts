// What a message to the assistant, or an answer, an approval or a decision,
// waits for before the core takes it (NF-05, ACW-191). The core takes one
// command at a time (AD-16), so it waits while the core rebuilds a part, and
// behind a change the user made just before. The print checks hold nothing up.
import type { CoreState } from './core-state.svelte';
import type { MessageKey } from './i18n/index.svelte';
import { partName } from './names.svelte';

type Known = Pick<CoreState, 'telling' | 'meshes' | 'pendingChange' | 'fixes' | 'optimize'>;
type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

/** The wait in words, or `null` when nothing waits. */
export function turnWait({ telling, meshes, pendingChange, fixes, optimize }: Known, t: Translate): string | null {
  if (telling === null) return null;
  // The core rebuilds the model's parts in this order, then the preview's.
  const rebuilding = [...meshes, ...(pendingChange?.meshes ?? [])].find((mesh) => mesh.state === 'building');
  if (rebuilding) return t('chat.waits.part', { part: partName(rebuilding.part) });
  if (telling === 'queued') return t('chat.waits.change');
  if (optimize?.searching) return t('chat.waits.optimize', { part: partName(optimize.part) });
  return t(fixes?.searching ? 'chat.waits.fixes' : 'chat.waits.other');
}
