<script lang="ts">
  // The icon of a tool in the bars above the model (`lib/tool-icons.ts`).
  import type { BarTool } from '../lib/bar-tools';
  import { TOOL_ICONS } from '../lib/tool-icons';

  let { tool, size = 18 }: { tool: BarTool; size?: number } = $props();
  const { lines, dashed, dotted, filled, tinted } = $derived(TOOL_ICONS[tool]);
</script>

<svg width={size} height={size} viewBox="0 0 20 20" aria-hidden="true">
  {#if tinted}<path class="fill" d={tinted} opacity="0.3" />{/if}
  {#if filled}<path class="fill" d={filled} />{/if}
  <path d={lines} />
  {#if dashed}<path d={dashed} stroke-dasharray="1.6 1.5" />{/if}
  {#if dotted}<path d={dotted} stroke-dasharray="0 2.75" />{/if}
</svg>

<style>
  svg {
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .fill {
    fill: currentColor;
    stroke: none;
  }
</style>
