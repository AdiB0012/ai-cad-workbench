<script lang="ts" module>
  // Line icons on a 16 px grid, drawn after the mockups.
  const PATHS = {
    cube: ['M8 1.5 14 5v6l-6 3.5L2 11V5z', 'M2 5l6 3.5L14 5M8 8.5v6'],
    panelLeft: ['M6.5 2.5v11'],
    panelBottom: ['M2 9.5h12'],
    panelRight: ['M9.5 2.5v11'],
    undo: ['M5.5 3.5 2.5 6.5l3 3', 'M2.5 6.5h7a4 4 0 0 1 0 8H8'],
    redo: ['M10.5 3.5l3 3-3 3', 'M13.5 6.5h-7a4 4 0 0 0 0 8H8'],
    sun: ['M8 1.5V3M8 13v1.5M1.5 8H3M13 8h1.5M3.4 3.4l1 1M11.6 11.6l1 1M3.4 12.6l1-1M11.6 4.4l1-1'],
    moon: ['M13.5 9.6A5.6 5.6 0 1 1 6.4 2.5a4.5 4.5 0 0 0 7.1 7.1z'],
    chevronLeft: ['M10 4 6 8l4 4'],
    chevronRight: ['M6 4l4 4-4 4'],
    chevronUp: ['M4 10l4-4 4 4'],
    chevronDown: ['M4 6l4 4 4-4'],
    chat: ['M2.5 3.5h11v7.5h-6L4.5 13.5V11h-2z'],
    fit: ['M2 5.5V2h3.5M10.5 2H14v3.5M14 10.5V14h-3.5M5.5 14H2v-3.5'],
    settings: ['M2.5 4.5h4M9.5 4.5h4M2.5 11.5h6M11.5 11.5h2'],
    close: ['M4 4l8 8M12 4l-8 8'],
    search: ['M10.2 10.2 13.5 13.5'],
  } as const;

  /** Circles as [cx, cy, r], for the icons that have them. */
  const CIRCLES: Partial<Record<keyof typeof PATHS, readonly (readonly [number, number, number])[]>> = {
    sun: [[8, 8, 3]],
    settings: [
      [8, 4.5, 1.5],
      [10, 11.5, 1.5],
    ],
    search: [[7, 7, 4.5]],
  };

  export type IconName = keyof typeof PATHS;
</script>

<script lang="ts">
  let { name, size = 16 }: { name: IconName; size?: number } = $props();
  const framed = $derived(name === 'panelLeft' || name === 'panelBottom' || name === 'panelRight');
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 16 16"
  fill="none"
  stroke="currentColor"
  stroke-width="1.5"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  {#if framed}<rect x="2" y="2.5" width="12" height="11" rx="2" />{/if}
  {#each CIRCLES[name] ?? [] as [cx, cy, r] (`${cx},${cy}`)}<circle {cx} {cy} {r} />{/each}
  {#each PATHS[name] as d (d)}<path {d} />{/each}
</svg>

<style>
  svg {
    flex: none;
  }
</style>
