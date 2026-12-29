<script lang="ts">
  // What a tool of a bar does, for someone who has not used it: a picture of
  // before and after, one sentence, and what the tool needs first while it is
  // grey (docs/architecture.md, "Tool bars").
  import type { ComponentProps } from 'svelte';
  import { toolSentence, type BarTool } from '../lib/bar-tools';
  import { t } from '../lib/i18n/index.svelte';
  import { toolPictures } from '../lib/tool-pictures';
  import HoverCard from './HoverCard.svelte';
  import SolidPicture from './SolidPicture.svelte';

  let { tool, ...card }: { tool: BarTool } & Omit<ComponentProps<typeof HoverCard>, 'of' | 'text' | 'children'> = $props();

  const pictures = $derived(toolPictures(tool));
</script>

<HoverCard {...card} of={tool} text={t(toolSentence(tool))}>
  <div class="pictures" aria-hidden="true">
    <span class="picture"><SolidPicture {...pictures.before} /></span>
    <svg class="to" width="14" height="14" viewBox="0 0 16 16"><path d="M2.5 8h11M9.5 4l4 4-4 4" /></svg>
    <span class="picture"><SolidPicture {...pictures.after} /></span>
  </div>
</HoverCard>

<style>
  .pictures {
    display: flex;
    align-items: center;
    gap: 5px;
    margin-bottom: 8px;
  }
  .picture {
    flex: 1 1 0;
    aspect-ratio: 92 / 72;
    background: var(--card-head);
    border-radius: 7px;
  }
  .to {
    flex: none;
    fill: none;
    stroke: var(--muted);
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
