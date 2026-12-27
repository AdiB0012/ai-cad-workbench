<script lang="ts" module>
  // Line icons on a 16 px grid, drawn after the mockups.
  const PATHS = {
    cube: ['M8 1.5 14 5v6l-6 3.5L2 11V5z', 'M2 5l6 3.5L14 5M8 8.5v6'],
    panelLeft: ['M6.5 2.5v11'],
    panelBottom: ['M2 9.5h12'],
    panelRight: ['M9.5 2.5v11'],
    undo: ['M5.5 3.5 2.5 6.5l3 3', 'M2.5 6.5h7a4 4 0 0 1 0 8H8'],
    redo: ['M10.5 3.5l3 3-3 3', 'M13.5 6.5h-7a4 4 0 0 0 0 8H8'],
    chevronLeft: ['M10 4 6 8l4 4'],
    chevronRight: ['M6 4l4 4-4 4'],
    chevronUp: ['M4 10l4-4 4 4'],
    chevronDown: ['M4 6l4 4 4-4'],
    check: ['M3.5 8.5l3 3 6-7'],
    copy: ['M6 5.5h7.5v8H6z', 'M10 5.5v-3H2.5v8H6'],
    chat: ['M2.5 3.5h11v7.5h-6L4.5 13.5V11h-2z'],
    plus: ['M8 3.5v9M3.5 8h9'],
    ready: ['M2.5 2.5h4.5v4.5H2.5z', 'M9 2.5h4.5v4.5H9z', 'M2.5 9h4.5v4.5H2.5z', 'M9 9h4.5v4.5H9z'],
    history: ['M2.6 6.2A5.75 5.75 0 1 1 2.25 8.4', 'M2.4 3v3.3h3.3', 'M8 4.9V8.2l2.3 1.4'],
    version: ['M4.5 2.5h7v11L8 10.6l-3.5 2.9z'],
    fit: ['M2 5.5V2h3.5M10.5 2H14v3.5M14 10.5V14h-3.5M5.5 14H2v-3.5'],
    settings: ['M2.5 4.5h4M9.5 4.5h4M2.5 11.5h6M11.5 11.5h2'],
    close: ['M4 4l8 8M12 4l-8 8'],
    search: ['M10.2 10.2 13.5 13.5'],
    eye: ['M1.5 8S4 3.5 8 3.5 14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8z'],
    eyeOff: ['M4.2 4.6C2.5 5.9 1.5 8 1.5 8S4 12.5 8 12.5c1.4 0 2.6-.5 3.6-1.2', 'M6.6 3.7C7 3.6 7.5 3.5 8 3.5c4 0 6.5 4.5 6.5 4.5s-.5.9-1.4 1.9', 'M2.5 2.5l11 11'],
    only: ['M8 1.5V4M8 12v2.5M1.5 8H4M12 8h2.5'],
    select: ['M3 2.5 12.5 7l-4 1.5-1.5 4z', 'M8.5 8.5 12.5 12.5'],
    measure: ['M2 11.5 11.5 2 14 4.5 4.5 14z', 'M5.5 8l1.5 1.5M7.5 6l1.5 1.5M9.5 4l1.5 1.5'],
    section: ['M4 2.5h8A1.5 1.5 0 0 1 13.5 4v8a1.5 1.5 0 0 1-1.5 1.5H4A1.5 1.5 0 0 1 2.5 12V4A1.5 1.5 0 0 1 4 2.5z'],
    transparency: ['M3.5 2h5A1.5 1.5 0 0 1 10 3.5v5A1.5 1.5 0 0 1 8.5 10h-5A1.5 1.5 0 0 1 2 8.5v-5A1.5 1.5 0 0 1 3.5 2z'],
    export: ['M8 2.5V10', 'M5 7l3 3 3-3', 'M2.5 10.5v3h11v-3'],
    open: ['M9.5 2.5h4V6.5', 'M13.5 2.5 8 8', 'M7 3.5H4A1.5 1.5 0 0 0 2.5 5v7A1.5 1.5 0 0 0 4 13.5h7a1.5 1.5 0 0 0 1.5-1.5V9'],
    attach: ['M10.5 5 6 9.5a1.5 1.5 0 0 0 2 2L13 6.5a3 3 0 0 0-4.5-4.5L3.5 7a4.5 4.5 0 0 0 6.5 6.5L13.5 10'],
    send: ['M8 13.5v-11', 'M3.5 7 8 2.5 12.5 7'],
    stop: ['M5 4.5h6A0.5 0.5 0 0 1 11.5 5v6a0.5 0.5 0 0 1-0.5 0.5H5A0.5 0.5 0 0 1 4.5 11V5A0.5 0.5 0 0 1 5 4.5z'],
    image: ['M3.5 2.5h9a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1h-9a1 1 0 0 1-1-1v-9a1 1 0 0 1 1-1z', 'M2.5 11 6 7.5l3 3 1.5-1.5 3 3'],
    printer: ['M4.5 6V2.5h7V6', 'M4.5 11.5h-2V6h11v5.5h-2', 'M4.5 9.5h7v4h-7z'],
    edit: ['M3 13l.6-2.9L10.9 2.8l2.3 2.3L5.9 12.4z'],
    remove: ['M3 4.5h10M6.5 4.5V3h3v1.5M4.5 4.5l.6 8.5h5.8l.6-8.5'],
    slider: ['M2 8h5M10 8h4'],
    tool: ['M10.5 2.5a3 3 0 0 0-2.8 4L2.8 11.4a1.3 1.3 0 0 0 1.8 1.8l4.9-4.9a3 3 0 0 0 4-2.8l-1.8 1-1.7-.5-.5-1.7z'],
    sketch: ['M2.5 13.5l.8-3.2 7.4-7.4a1.2 1.2 0 0 1 1.7 0l.7.7a1.2 1.2 0 0 1 0 1.7l-7.4 7.4z', 'M9.3 4.3l2.4 2.4', 'M9 13.5h4.5'],
    rect: ['M2 4h12v8H2z'],
    rounded: ['M4.5 4h7A2.5 2.5 0 0 1 14 6.5v3a2.5 2.5 0 0 1-2.5 2.5h-7A2.5 2.5 0 0 1 2 9.5v-3A2.5 2.5 0 0 1 4.5 4z'],
    circle: ['M8 2.5a5.5 5.5 0 1 1 0 11 5.5 5.5 0 0 1 0-11z'],
    slot: ['M5 4.5h6a3.5 3.5 0 0 1 0 7H5a3.5 3.5 0 0 1 0-7z'],
    polygon: ['M5 2.8h6L14 8l-3 5.2H5L2 8z'],
    wing: ['M14.2 10.4C9.5 8.6 7 5 4 5 2.5 5 1.6 6 1.6 7.2c0 1.7 2 2.3 4.2 2.6 2.7.3 5.5.5 8.4.6z'],
    extrude: ['M2.5 9.5 8 7l5.5 2.5L8 12z', 'M2.5 9.5v1.8L8 14l5.5-2.7V9.5', 'M8 5V1.5M5.8 3.5 8 1.5l2.2 2'],
    revolve: ['M8 1.5v3M8 6.5v3M8 11.5v3', 'M10.8 5.2c1.7.5 2.7 1.4 2.7 2.6 0 1.9-2.5 3.2-5.5 3.2s-5.5-1.3-5.5-3.2c0-1.2 1-2.1 2.7-2.6', 'M3.4 3.6l1.8 1.6-1.6 1.8'],
    loft: ['M5 2.5h6v3H5z', 'M2 10.5h12v3H2z', 'M5 5.5l-3 5M11 5.5l3 5'],
    fillet: ['M2.5 13.5V8A5.5 5.5 0 0 1 8 2.5h5.5'],
    hole: ['M2.5 4.5 8 2l5.5 2.5v7L8 14l-5.5-2.5z'],
    pattern: ['M2.5 2.5h4v4h-4z', 'M9.5 9.5h4v4h-4z'],
    mirror: ['M5.5 4v8l-4-1.5v-5z', 'M10.5 4v8l4-1.5v-5z'],
    why: ['M6.2 6.4a1.8 1.8 0 1 1 2.7 1.5c-.6.4-.9.7-.9 1.4', 'M8 11.3v.1'],
    library: ['M2.5 2.5h3v11h-3z', 'M5.5 2.5h3v11h-3z', 'M9.6 3.6l2.4-.7 2.8 9.7-2.4.7z'],
    component: ['M4.5 4.5h7v9h-7z', 'M8 4.5v-3M6.5 7v4M9.5 7v4M4.5 13.5H2.5M11.5 13.5h2'],
    gear: ['M8 4.2a3.8 3.8 0 1 0 0 7.6a3.8 3.8 0 0 0 0-7.6z', 'M8 7a1 1 0 1 0 0 2a1 1 0 0 0 0-2z', 'M8 4.2V2M8 14v-2.2M4.2 8H2M14 8h-2.2M5.3 5.3L3.8 3.8M12.2 12.2l-1.5-1.5M5.3 10.7l-1.5 1.5M12.2 3.8l-1.5 1.5'],
    import: ['M8 2v7.5', 'M5 6.5l3 3 3-3', 'M5 4.5H2.5v9h11v-9H11'],
    page: ['M4 1.5h5.5l3 3v10H4z', 'M6 7h4.5M6 9.5h4.5M6 12h3'],
    lock: ['M4 7.5h8v6H4z', 'M5.5 7.5V5a2.5 2.5 0 0 1 5 0v2.5'],
    unlock: ['M4 7.5h8v6H4z', 'M5.5 7.5V5a2.5 2.5 0 0 1 4.8-1'],
  } as const;

  /** Dashed lines, as [path, dash pattern], for the icons that have them. */
  const DASHED: Partial<Record<keyof typeof PATHS, readonly (readonly [string, string])[]>> = {
    section: [['M2.5 8h11', '2 2']],
    fillet: [['M2.5 5V2.5H5', '1.5 1.5']],
    pattern: [
      ['M9.5 2.5h4v4h-4z', '1.5 1.5'],
      ['M2.5 9.5h4v4h-4z', '1.5 1.5'],
    ],
    mirror: [['M8 1.5v13', '2 2']],
    transparency: [['M7.5 6h5A1.5 1.5 0 0 1 14 7.5v5a1.5 1.5 0 0 1-1.5 1.5h-5A1.5 1.5 0 0 1 6 12.5v-5A1.5 1.5 0 0 1 7.5 6z', '2 1.5']],
  };

  /** Circles as [cx, cy, r], for the icons that have them. */
  const CIRCLES: Partial<Record<keyof typeof PATHS, readonly (readonly [number, number, number])[]>> = {
    settings: [
      [8, 4.5, 1.5],
      [10, 11.5, 1.5],
    ],
    search: [[7, 7, 4.5]],
    slider: [[8.5, 8, 1.5]],
    eye: [[8, 8, 2]],
    only: [[8, 8, 4]],
    hole: [[8, 8, 2.5]],
    why: [[8, 8, 6]],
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
  {#each DASHED[name] ?? [] as [d, dash] (d)}<path {d} stroke-dasharray={dash} />{/each}
</svg>

<style>
  svg {
    flex: none;
  }
</style>
