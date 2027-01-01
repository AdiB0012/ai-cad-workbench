// The icons of the tools in the bars above the model, as lines on a 20 px
// grid. Those of the mockups that a beginner can read stay as they are drawn
// there; the others show what the tool does to a shape. They are apart from
// `Icon.svelte`, whose grid is 16 px.
import type { BarTool } from './bar-tools';

/** Lines, and what is dashed, dotted or filled among them. */
export interface ToolIcon {
  lines: string;
  /** Dashed: an axis, a copy, or what is only thought. */
  dashed?: string;
  /** Dotted: what goes away. */
  dotted?: string;
  /** Filled: a hole, a point, or what two parts share. */
  filled?: string;
  /** Filled lightly: the flat outline a body grows from. */
  tinted?: string;
}

/** A circle as path data. */
const circle = (x: number, y: number, r: number, ry = r): string => `M${x - r} ${y}a${r} ${ry} 0 1 0 ${2 * r} 0a${r} ${ry} 0 1 0 ${-2 * r} 0z`;

export const TOOL_ICONS: Record<BarTool, ToolIcon> = {
  sketch: { lines: 'M3.5 17.5h13M5.2 14.8l.6-3.4 7.4-7.4 2.8 2.8-7.4 7.4zM11.6 5.6l2.8 2.8' },
  extrude: { lines: 'M2.5 9.5l5.5-2.8 5.5 2.8-5.5 2.8zM2.5 9.5v4.5l5.5 2.8 5.5-2.8V9.5M8 12.3v4.5M16.8 12.5V3.5M14.8 5.5l2-2 2 2' },
  revolve: {
    lines: 'M10 3h5.5v3.5L12.5 9v3H10M15.2 13.6c1.2.4 1.8.9 1.8 1.4 0 1.4-3.1 2.4-7 2.4s-7-1-7-2.4c0-.8 1-1.5 2.8-2M4 11l2 1.9-1.9 2',
    dashed: 'M10 2v13',
    tinted: 'M10 3h5.5v3.5L12.5 9v3H10z',
  },
  loft: {
    lines: `${circle(10, 3.8, 3.4, 1.5)}M3 14.5l7 3 7-3M6.6 4c0 4.5-1.8 7-3.6 10.5M13.4 4c0 4.5 1.8 7 3.6 10.5`,
    tinted: 'M3 14.5l7-3 7 3-7 3z',
  },
  fillet: { lines: 'M3.5 17v-5.5a8 8 0 0 1 8-8H17', dotted: 'M3.5 6.3V3.5h2.8' },
  hole: { lines: 'M2 8l8-4 8 4-8 4zM2 8v4.5l8 4 8-4V8M10 12v4.5', filled: circle(10, 8, 3, 1.4) },
  pattern: { lines: 'M4 3h3.5a1 1 0 0 1 1 1v3.5a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1z', dashed: 'M12.5 3H17v5.5h-5.5V3zM4 11.5h4.5V17H3v-5.5zM12.5 11.5H17V17h-5.5v-5.5z' },
  mirror: { lines: 'M7.5 5L3 15h4.5z', dashed: 'M10 2.5v15M12.5 5L17 15h-4.5z' },
  gear: {
    lines: `M15.7 8.5L17.7 8.7L17.7 11.3L15.7 11.5L15.1 13L16.3 14.6L14.6 16.3L13 15.1L11.5 15.7L11.3 17.7L8.7 17.7L8.5 15.7L7 15.1L5.4 16.3L3.7 14.6L4.9 13L4.3 11.5L2.3 11.3L2.3 8.7L4.3 8.5L4.9 7L3.7 5.4L5.4 3.7L7 4.9L8.5 4.3L8.7 2.3L11.3 2.3L11.5 4.3L13 4.9L14.6 3.7L16.3 5.4L15.1 7z${circle(10, 10, 2.1)}`,
  },
  component: { lines: `M6.5 4.5h6a2 5.5 0 0 1 0 11h-6${circle(6.5, 10, 2.2, 5.5)}M14.5 10h4`, filled: circle(6.5, 10, 1) },
  import: { lines: 'M8 6V2.5h5.5l4 4v11H8V14M13.5 2.5v4h4M2 10h8.5M8 7.5l2.5 2.5L8 12.5' },

  place: { lines: 'M10 11.5c-2.6-2.7-3.8-4.3-3.8-6a3.8 3.8 0 0 1 7.6 0c0 1.7-1.2 3.3-3.8 6zM6.5 11.9L2.5 14l7.5 3.8 7.5-3.8-4-2.1', filled: circle(10, 5.4, 1.1) },
  joint: { lines: `${circle(5.5, 14, 2.2)}M7.7 14H18M6.7 12.2l5.6-9M16.3 10.8a11 11 0 0 0-3.2-5M16.7 8.6l-.4 2.3-2.2-.6` },
  interface: { lines: 'M2 5l5.5-2.5v12L2 17zM12.5 5L18 2.5v12L12.5 17z', dashed: 'M9 9.8h2.5', filled: [circle(4.75, 7.7, 1), circle(4.75, 12, 1), circle(15.25, 7.7, 1), circle(15.25, 12, 1)].join('') },
  skeleton: { lines: 'M2 13l8-3.8 8 3.8-8 3.8z', dashed: 'M10 1.8V13', filled: circle(10, 13, 1.6) },
  guides: { lines: 'M2.5 12.5c2-3 4.5-4.5 7.5-4.5s5.5 1.5 7.5 4.5c-2 3-4.5 4.5-7.5 4.5s-5.5-1.5-7.5-4.5z', dashed: 'M2 4h16', filled: circle(10, 12.5, 2) },
  interference: { lines: 'M3.5 4.5h7a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1h-7a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1zM9.5 8h7a1 1 0 0 1 1 1v6.5a1 1 0 0 1-1 1h-7a1 1 0 0 1-1-1V9a1 1 0 0 1 1-1z', filled: 'M8.5 8h3v5.5h-3z' },
  explode: { lines: 'M4 4.8l6-2.7 6 2.7-6 2.7zM4 13l6-2.7 6 2.7-6 2.7zM4 13v2.2l6 2.7 6-2.7V13', dotted: 'M4 7.3v3.5M16 7.3v3.5' },

  optimize: { lines: 'M2.6 15.6L11.4 6.8l2 2-8.8 8.8zM9.3 8.9l2 2M15.6 2v3.4M13.9 3.7h3.4M16.9 11v3M15.4 12.5h3M7.3 2.6v3M5.8 4.1h3' },
  orient: { lines: 'M2.5 17h15M7 10h6a1 1 0 0 1 1 1v3a1 1 0 0 1-1 1H7a1 1 0 0 1-1-1v-3a1 1 0 0 1 1-1zM4.8 7.5a6 6 0 0 1 9.8-2.2M15 2.8v2.8h-2.8' },
  split: { lines: 'M3.5 5h4a1 1 0 0 1 1 1v8a1 1 0 0 1-1 1h-4a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1zM12.5 5h4a1 1 0 0 1 1 1v8a1 1 0 0 1-1 1h-4a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1z', dashed: 'M10 2.5v15' },
  plate: { lines: 'M2 12.5l8-4 8 4-8 4zM6 10.5l8 4M14 10.5l-8 4M8 9.5V6.8l2-1 2 1v2.7' },
  export: { lines: 'M13 5.8v.7l-4-4H4a1 1 0 0 0-1 1v13a1 1 0 0 0 1 1h8a1 1 0 0 0 1-1V14M9 2.5v4h4M8 10.5h10M15.5 8l2.5 2.5-2.5 2.5' },
  open: { lines: 'M12 3h5v5M17 3l-7.5 7.5M8.5 4.5H5A1.5 1.5 0 0 0 3.5 6v9A1.5 1.5 0 0 0 5 16.5h9a1.5 1.5 0 0 0 1.5-1.5v-3.5' },
  print: { lines: 'M6 7V3h8v4M5.8 14H3V7h14v7h-2.8M6 11h8v6H6zM8 14h4' },
  mark: { lines: 'M6 7V3h8v4M5.5 14H3V7h14v3M6 11h5M6 11v6h3M11.5 14.8l2 2 4-4.5' },
  report: { lines: 'M2.5 9.5h5v4.5h5V9.5h5v8h-15zM8.2 2.5h3.6v8.3H8.2z' },

  mass: { lines: `M5.5 8h9l2 8.5h-13z${circle(10, 5.3, 2)}` },
  centre: { lines: circle(10, 10, 6.5), filled: 'M10 3.5a6.5 6.5 0 0 1 6.5 6.5H10zM10 16.5A6.5 6.5 0 0 1 3.5 10H10z' },
  balance: { lines: `M2.5 8.8h15M10 8.8l3.8 7.7H6.2zM12.6 4.4h4.2v4.4${circle(5.2, 6.2, 2.3)}M12.6 4.4v4.4` },
  strength: { lines: 'M3 3v14M3 7.5h5.5c3.5 0 6 1.3 8.5 4l-2.2 2.3c-2-1.9-3.8-2.8-6.3-2.8H3M16 1.8v5.7M14 5.6l2 2 2-2' },
  overhang: { lines: 'M2 17.5h16M4 17.5V3h12.5v4h-8v10.5', dotted: 'M12 9.6v5.7M15.5 9.6v5.7' },
  compare: { lines: 'M3.5 3.5H8a1 1 0 0 1 1 1v11a1 1 0 0 1-1 1H3.5a1 1 0 0 1-1-1v-11a1 1 0 0 1 1-1zM12 3.5h4.5a1 1 0 0 1 1 1v11a1 1 0 0 1-1 1H12a1 1 0 0 1-1-1v-11a1 1 0 0 1 1-1zM4.7 13.5V11M6.8 13.5V8M13.2 13.5v-2.2M15.3 13.5V7' },
};
