<script lang="ts">
  // What a tool of a bar does, for someone who has not used it: a picture of
  // before and after, one sentence, and what the tool needs first while it is
  // grey (docs/architecture.md, "Tool bars"). It stands below the bar and
  // above everything else in the window, so nothing of the view cuts it off.
  import { toolSentence, type BarTool } from '../lib/bar-tools';
  import { t } from '../lib/i18n/index.svelte';
  import { toolPictures } from '../lib/tool-pictures';
  import SolidPicture from './SolidPicture.svelte';

  let {
    id,
    tool,
    name,
    why,
    at,
    onpointerenter,
    onpointerleave,
  }: {
    id: string;
    tool: BarTool;
    name: string;
    /** Why the tool cannot be used now, or `null` when it can. */
    why: string | null;
    /** The middle of the button and the lower edge of the bar, in the window. */
    at: { middle: number; bottom: number };
    onpointerenter: () => void;
    onpointerleave: () => void;
  } = $props();

  const WIDTH = 276;
  /** The gap to the bar and to the window's edges. */
  const GAP = 8;

  const left = $derived(Math.max(GAP, Math.min(at.middle - WIDTH / 2, window.innerWidth - GAP - WIDTH)));
  const pictures = $derived(toolPictures(tool));

  // What holds the bar clips its content and is the frame of all that is fixed in it.
  function toWindow(card: HTMLElement): () => void {
    document.body.append(card);
    return () => card.remove();
  }
</script>

<div
  class="tool-card"
  role="tooltip"
  {id}
  data-tool={tool}
  style:left={`${left}px`}
  style:top={`${at.bottom + GAP}px`}
  style:width={`${WIDTH}px`}
  {onpointerenter}
  {onpointerleave}
  {@attach toWindow}
>
  <div class="pictures" aria-hidden="true">
    <span class="picture"><SolidPicture {...pictures.before} /></span>
    <svg class="to" width="14" height="14" viewBox="0 0 16 16"><path d="M2.5 8h11M9.5 4l4 4-4 4" /></svg>
    <span class="picture"><SolidPicture {...pictures.after} /></span>
  </div>
  <!-- The button says its name itself. -->
  <strong aria-hidden="true">{name}</strong>
  <p>{t(toolSentence(tool))}</p>
  {#if why}<p class="why">{why}</p>{/if}
</div>

<style>
  .tool-card {
    position: fixed;
    z-index: 40;
    box-sizing: border-box;
    padding: 10px 12px 11px;
    background: var(--card);
    color: var(--text);
    border: 1px solid var(--card-line);
    border-radius: 10px;
    box-shadow: var(--elev-2);
    font-size: 12px;
    line-height: 1.45;
  }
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
  strong {
    font-size: 13px;
    font-weight: 600;
  }
  p {
    margin: 2px 0 0;
  }
  .why {
    margin-top: 8px;
    padding: 6px 8px;
    background: var(--warn-soft);
    border-radius: 6px;
  }
</style>
