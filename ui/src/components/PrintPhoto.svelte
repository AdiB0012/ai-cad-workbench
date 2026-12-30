<script lang="ts">
  // The photo of a print that went wrong (F-907), as the core serves it from
  // the project. A clone of the project lacks it, since git leaves photos out.
  import { getContext } from 'svelte';
  import type { PhotoView } from '../lib/core';
  import type { CoreState } from '../lib/core-state.svelte';
  import { t } from '../lib/i18n/index.svelte';

  let { photo }: { photo: PhotoView } = $props();

  const core = getContext<CoreState>('core');

  let shown = $state<string | null>(null);
  let gone = $state(false);

  $effect(() => {
    const { file, missing } = photo;
    gone = missing;
    if (missing) return;
    let url: string | null = null;
    let left = false;
    core.loadImage(file).then(
      (bytes) => {
        if (left) return;
        url = URL.createObjectURL(bytes);
        shown = url;
      },
      () => {
        if (!left) gone = true;
      },
    );
    return () => {
      left = true;
      shown = null;
      if (url) URL.revokeObjectURL(url);
    };
  });
</script>

{#if gone}
  <p class="gone">{t('printFailure.photoMissing')}</p>
{:else if shown}
  <img src={shown} alt={t('printFailure.photoOf')} />
{/if}

<style>
  img {
    display: block;
    max-width: 100%;
    max-height: 110px;
    border: 1px solid var(--card-line);
    border-radius: 6px;
  }
  .gone {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
</style>
