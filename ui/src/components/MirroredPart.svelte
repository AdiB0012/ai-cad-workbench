<script lang="ts">
  // What the project tree shows in place of the features of a part that is
  // the mirror image of another one and follows it (F-101;
  // docs/architecture.md, "Mirrored parts"): where to change it, what its
  // texts say here, and the ways to let it go its own way.
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { PartView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';
  import { textsOf } from '../lib/menu/mirror';
  import { pickedOn } from '../lib/mirror-actions';
  import { featureName, partName } from '../lib/names.svelte';
  import { selectionLabel } from '../lib/selection-label';
  import ActionButton from './ActionButton.svelte';
  import EditResultLine from './EditResultLine.svelte';

  let { part, of }: { part: PartView; of: string } = $props();

  const core = getContext<CoreState>('core');
  const actions = getContext<Actions>('actions');

  const there = $derived(textsOf(core.parts.find(({ id }) => id === of) ?? { features: [] }));
  const texts = $derived(textsOf(part).map((text) => ({ ...text, there: there.find(({ id }) => id === text.id)?.says ?? '' })));
  const picked = $derived(pickedOn(core, part.id));
  /** Why the part could not go its own way. */
  const refused = $derived.by(() => {
    const { tool, input, result } = core.answer ?? {};
    return tool === 'mirror_part' && (input as { part?: unknown }).part === part.id && result && !result.ok ? result : null;
  });
</script>

<div class="mirrored" role="group" aria-label={t('mirror.originalTitle', { of: partName(of) })}>
  <p>{t('mirror.follows', { part: part.name, of: partName(of) })}</p>
  {#each texts as text (text.id)}
    <p class="says">{t('mirror.says', { text: featureName(part.id, text.id), here: text.says, there: text.there })}</p>
  {/each}
  {#if picked && actions.has(`mirror.there.${part.id}`)}
    <div class="picked">
      <span>{selectionLabel(picked)}</span>
      <ActionButton id={`mirror.there.${part.id}`} variant="text" tone="secondary" />
    </div>
  {/if}
  <div class="ways">
    <ActionButton id={`mirror.settings.${part.id}`} variant="text" tone="secondary" />
    <ActionButton id={`mirror.free.${part.id}`} variant="text" tone="secondary" />
  </div>
  {#if refused}<EditResultLine result={refused} />{/if}
</div>

<style>
  .mirrored {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 4px 8px 6px 22px;
    font-size: 12px;
  }
  p {
    margin: 0;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .says {
    color: var(--text);
  }
  .picked,
  .ways {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  .picked span {
    overflow-wrap: anywhere;
  }
</style>
