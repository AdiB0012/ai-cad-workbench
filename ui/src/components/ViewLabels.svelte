<script lang="ts">
  // What the view writes on the model (F-109; docs/architecture.md,
  // "Labels"): names, changed sizes and the signs of findings, each with a
  // line to its face. They stand over the canvas as elements of the page, so
  // they keep their size at any zoom. After each frame the scene draws, every
  // label looks for a spot of its face that shows, and all of them for room.
  // Looking behind a large model costs time, so a frame gets a share of it:
  // the labels it does not reach keep their spots until the next one (NF-01).
  // The sizes of what is picked are buttons: a click opens the field in its
  // place (F-107), and an arrow at a flat face drags it. The label that is
  // typed in stays where it was opened, and the one that is dragged goes with
  // its face.
  import { getContext } from 'svelte';
  import type { Actions } from '../lib/actions';
  import type { OnModel } from '../lib/edit/on-model.svelte';
  import { ownSizeName, ownSizeText } from '../lib/edit/own-size';
  import { t } from '../lib/i18n/index.svelte';
  import type { ViewLabel } from '../lib/labels';
  import { heldIn, lineEnd, placeBeside, placeLabels, within, type Point, type Rect } from '../lib/viewport/label-places';
  import { panelsAround } from '../lib/viewport/panels';
  import type { BodySpot, ViewportScene } from '../lib/viewport/scene';
  import Icon from './Icon.svelte';
  import SizeField from './SizeField.svelte';
  import WhyAnswer from './WhyAnswer.svelte';

  interface Props {
    scene: ViewportScene;
    labels: ViewLabel[];
    onModel: OnModel;
    /** Where the last click picked: no label covers it. */
    clicked: Point | null;
    /** Why no size can be changed now, in words, or `null` when they can. */
    locked: string | null;
    /** Whether a click belongs to the model, as while measuring: a sign then takes none. */
    quiet: boolean;
  }
  let { scene, labels, onModel, clicked, locked, quiet }: Props = $props();

  const actions = getContext<Actions>('actions');

  /** How long a frame may look for the spots that show, in ms. */
  const LOOK_MS = 3;
  /** Signs that say the same are one this near to each other, in pixels: a thin wall names both its sides. */
  const SAME_PX = 32;
  /** How far from its face the middle of an arrow stands, and half the room it takes, in pixels. */
  const ARROW_OUT = 26;
  const ARROW_ROOM = 14;
  /** The least part of a face's way that shows on the screen for a drag along it: the sine of about 10 degrees. */
  const LEAST_WAY = 0.17;

  let layer: HTMLElement;

  /** Where each label stood last, to open a field there. */
  const stood = new Map<string, Rect>();
  /** The label that is typed in or dragged: where it stands, and for a drag where its face was on the screen when it began. */
  let pin: { id: string; at: Point; from: Point | null } | null = null;
  /** How far along the face's way the drag holds it. */
  let heldAt = 0;
  /** The size that gets the focus as soon as it shows: what is hidden takes none, and loses the one it had. */
  let toFocus: string | null = null;

  /** A label as it stands. */
  interface Standing {
    label: ViewLabel;
    box: HTMLElement;
    line: SVGGElement;
    /** What drags the size, for one that can be dragged. */
    arrow: HTMLElement | null;
    size: Point;
    spots: BodySpot[];
    /** The spot it points at, or `null` while none shows. */
    spot: BodySpot | null;
    /** The view changed since its spots were looked at. */
    stale: boolean;
  }

  /** Whether the user sees `spot`: it lies in the picture, beside the panels, and nothing of the model hides it. */
  function inSight(spot: BodySpot, taken: Rect[]): boolean {
    const at = scene.spotOnScreen(spot);
    return at !== null && !taken.some((rect) => within(at, rect)) && scene.sees(spot);
  }

  /** Where the face that is dragged is on the screen now. */
  function draggedTo(): Point | null {
    const { drag, pulled } = onModel;
    return drag && scene.screenPoint(drag.point.map((c, i) => c + drag.way[i]! * pulled) as typeof drag.point);
  }

  /** Puts the arrow of `item` beside its face, along the way the face moves, and answers the room it takes. */
  function putArrow(item: Standing, taken: Rect[]): Rect | null {
    const { arrow } = item;
    if (!arrow) return null;
    const { drag } = onModel;
    const stands = drag ?? (item.spot && scene.standsAt(item.spot));
    const spot = drag ? draggedTo() : item.spot && scene.spotOnScreen(item.spot);
    const run = stands && scene.runOnScreen(stands.point, stands.way);
    let room: Rect | null = null;
    if (spot && run && (drag || run.shows >= LEAST_WAY)) {
      const [x, y] = [spot[0] + ARROW_OUT * Math.cos(run.angle), spot[1] + ARROW_OUT * Math.sin(run.angle)];
      room = { left: x - ARROW_ROOM, top: y - ARROW_ROOM, width: 2 * ARROW_ROOM, height: 2 * ARROW_ROOM };
      if (!drag && taken.some((rect) => within([x, y], rect))) room = null;
      arrow.style.transform = `translate(${x.toFixed(1)}px, ${y.toFixed(1)}px) translate(-50%, -50%) rotate(${run.angle.toFixed(3)}rad)`;
    }
    arrow.style.visibility = room ? 'visible' : 'hidden';
    return room;
  }

  /** Where the field of `item` opens. It is larger than its label was, so it looks for room of its own: beside the model, else as a label does. */
  function besideModel(item: Standing, taken: Rect[], size: Point, own: Point): Rect | null {
    const spot = item.spot && scene.spotOnScreen(item.spot);
    if (!item.spot || !spot) return null;
    const model = scene.boxOnScreen(item.spot.body);
    return (model && placeBeside(spot, own, size, taken, model)) ?? placeLabels([{ kind: 'own', spot, size: own }], size, taken, scene.middleOnScreen())[0] ?? null;
  }

  /** Where the label that is typed in or dragged stands now. It keeps its place, or goes with its face, and never leaves the picture. */
  function pinned(item: Standing, taken: Rect[], size: Point): Rect {
    const [width, height] = [item.box.offsetWidth, item.box.offsetHeight];
    const from = draggedTo();
    if (pin?.id !== item.label.id) {
      const at = (onModel.drag ? null : besideModel(item, taken, size, [width, height])) ?? stood.get(item.label.id) ?? { left: (size[0] - width) / 2, top: (size[1] - height) / 3 };
      pin = { id: item.label.id, at: [at.left, at.top], from };
    }
    const [dx, dy] = from && pin.from ? [from[0] - pin.from[0], from[1] - pin.from[1]] : [0, 0];
    return heldIn({ left: pin.at[0] + dx, top: pin.at[1] + dy, width, height }, size);
  }

  function put(standing: Standing[], panels: Rect[]): void {
    const size: Point = [layer.clientWidth, layer.clientHeight];
    const seen: { item: Standing; spot: Point }[] = [];
    const { active } = onModel;
    if (active === null) pin = null;
    const taken = [...panels];
    for (const item of standing) {
      const room = putArrow(item, panels);
      if (room) taken.push(room);
    }
    const own = standing.find((item) => item.label.id === active);
    const place = own && pinned(own, panels, size);
    if (own && place) {
      taken.push(place);
      const spot = draggedTo() ?? (own.spot && scene.spotOnScreen(own.spot));
      show(own, place, spot);
    }
    for (const item of standing) {
      const spot = item !== own && item.spot && scene.spotOnScreen(item.spot);
      if (!spot) continue;
      const { sign } = item.label;
      // They say the same, so the one that stays leaves out no finding.
      const same = (other: Standing) => sign !== undefined && other.label.sign?.title === sign.title;
      if (seen.some((s) => same(s.item) && Math.hypot(s.spot[0] - spot[0], s.spot[1] - spot[1]) < SAME_PX)) continue;
      seen.push({ item, spot });
    }
    const wanted = seen.map(({ item, spot }) => ({ kind: item.label.kind, spot, size: item.size }));
    const places = seen.length > 0 ? placeLabels(wanted, size, taken, scene.middleOnScreen(), clicked ? [clicked] : []) : [];
    const shown = new Map(seen.flatMap(({ item, spot }, i) => (places[i] ? [[item, { spot, place: places[i] }]] : [])));
    for (const item of standing) {
      if (item === own) continue;
      const at = shown.get(item);
      show(item, at?.place ?? null, at?.spot ?? null);
    }
    giveFocus(standing);
  }

  /** Gives the size that waits for the focus it, once it shows. When the user went on to something else, that keeps it. */
  function giveFocus(standing: Standing[]): void {
    if (toFocus === null) return;
    const box = standing.find((item) => item.label.id === toFocus)?.box;
    const { activeElement } = document;
    const free = activeElement === null || activeElement === document.body || activeElement === box;
    if (box && free && box.style.visibility === 'hidden') return;
    if (free) box?.focus({ preventScroll: true });
    toFocus = null;
  }

  /** Draws the label at `place`, with its line to `spot`; without a place it stays away, and without a spot its line does. */
  function show({ label, box, line: group }: Standing, place: Rect | null, spot: Point | null): void {
    if (!place && label.own && box === document.activeElement) toFocus = label.id;
    box.style.visibility = place ? 'visible' : 'hidden';
    group.style.visibility = place && spot ? 'visible' : 'hidden';
    if (!place) return;
    if (label.own) stood.set(label.id, place);
    box.style.transform = `translate(${Math.round(place.left)}px, ${Math.round(place.top)}px)`;
    if (!spot) return;
    const [x, y] = lineEnd(spot, place);
    const [line, dot] = [group.firstElementChild!, group.lastElementChild!];
    for (const [name, value] of Object.entries({ x1: spot[0], y1: spot[1], x2: x, y2: y })) line.setAttribute(name, value.toFixed(1));
    dot.setAttribute('cx', spot[0].toFixed(1));
    dot.setAttribute('cy', spot[1].toFixed(1));
  }

  /** The spot the label `id` points at now. */
  let spotOf: (id: string) => BodySpot | null = () => null;

  $effect(() => {
    const now = labels;
    const current = scene;
    const boxes = layer.querySelectorAll<HTMLElement>('[data-label]');
    const lines = layer.querySelectorAll<SVGGElement>('.lines > g');
    const arrows = new Map([...layer.querySelectorAll<HTMLElement>('[data-arrow]')].map((arrow) => [arrow.dataset.arrow, arrow]));
    const standing = now.map((label, i): Standing => {
      const box = boxes[i]!;
      const spots = label.places.flatMap((place) => current.spotsOn(place));
      const arrow = arrows.get(label.id) ?? null;
      return { label, box, line: lines[i]!, arrow, size: [box.offsetWidth, box.offsetHeight], spots, spot: null, stale: true };
    });
    spotOf = (id) => standing.find((item) => item.label.id === id)?.spot ?? null;
    let frame = 0;
    /** The label whose turn it is, so each gets one however long a look takes. */
    let turn = 0;
    const look = () => {
      cancelAnimationFrame(frame);
      const until = performance.now() + LOOK_MS;
      const taken = standing.length > 0 ? panelsAround(layer) : [];
      for (let i = 0; i < standing.length; i += 1) {
        const item = standing[turn % standing.length]!;
        if (item.stale) {
          item.spot = item.spots.find((spot) => inSight(spot, taken)) ?? null;
          item.stale = false;
        }
        turn += 1;
        if (performance.now() > until) break;
      }
      put(standing, taken);
      if (standing.some((item) => item.stale)) frame = requestAnimationFrame(look);
    };
    const moved = () => {
      for (const item of standing) item.stale = true;
      look();
    };
    const stop = current.followFrames(moved);
    moved();
    // A panel that opens, grows or closes over the view hides other spots and leaves other room.
    const later = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(moved);
    };
    const observer = new MutationObserver((changes) => {
      if (changes.some((change) => !layer.contains(change.target))) later();
    });
    observer.observe(layer.parentElement!, { childList: true, subtree: true, characterData: true });
    // An open field grows with what the core answers, and has to stay in the picture.
    const grown = new ResizeObserver(later);
    for (const { label, box } of standing) if (label.id === onModel.open?.id) grown.observe(box);
    return () => {
      stop();
      grown.disconnect();
      cancelAnimationFrame(frame);
      observer.disconnect();
    };
  });

  // The face goes where the drag takes it, ahead of the ghost, which waits
  // for the core (NF-01). Each move draws a frame, and the label follows it.
  $effect(() => {
    scene.setPulled(onModel.drag?.face ?? null, onModel.pulled);
  });

  const local = (event: PointerEvent): Point => {
    const { left, top } = layer.getBoundingClientRect();
    return [event.clientX - left, event.clientY - top];
  };

  function grab(event: PointerEvent & { currentTarget: HTMLElement }, label: ViewLabel): void {
    if (!event.isPrimary || !label.own || locked !== null) return;
    // The arrow stands at one spot of the face, so the drag starts from there.
    const spot = spotOf(label.id);
    const stands = spot && scene.standsAt(spot);
    if (!spot || spot.face === null || !stands) return;
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    heldAt = scene.alongLine(stands.point, stands.way, ...local(event));
    onModel.grab({ size: label.own.size, face: { body: spot.body, face: spot.face }, ...stands });
  }

  function pull(event: PointerEvent): void {
    const { drag } = onModel;
    if (drag) onModel.pull(scene.alongLine(drag.point, drag.way, ...local(event)) - heldAt);
  }

  /** Puts the field of the size `id` away, and the focus back on the size. */
  function close(id: string): void {
    toFocus = id;
    onModel.leave();
  }

  const canvas = () => layer.parentElement?.querySelector('canvas');

  /** The wheel zooms the view over a sign too. */
  function onwheel(event: WheelEvent): void {
    event.preventDefault();
    canvas()?.dispatchEvent(new WheelEvent(event.type, event));
  }

  /** Any button but the first is for the model below: a click opens its menu, and a drag moves the view. */
  function onpointerdown(event: PointerEvent): void {
    if (event.button === 0) return;
    event.preventDefault();
    canvas()?.dispatchEvent(new PointerEvent(event.type, event));
  }
</script>

<!-- A press of the pointer is for something else, so no size takes the focus after it. -->
<svelte:window onpointerdowncapture={() => (toFocus = null)} />

<div class="labels" class:quiet class:typed={onModel.open !== null} role="group" aria-label={t('labels.group')} bind:this={layer}>
  <svg class="lines" aria-hidden="true">
    {#each labels as label (label.id)}
      <g class={[label.kind, label.sign?.status, { away: label.own?.size.field === null }]}><line /><circle r="2.5" /></g>
    {/each}
  </svg>
  {#each labels as label (label.id)}
    {#if label.sign}
      {@const { action, status, title } = label.sign}
      <!-- The palette and the Checks tab reach each finding by the keyboard, so the signs are no stops of the Tab key. -->
      <button
        type="button"
        class={['label', 'sign', status]}
        data-label={label.id}
        data-action={action}
        tabindex="-1"
        aria-label={title}
        {title}
        onclick={() => actions.run(action)}
        oncontextmenu={(event) => event.preventDefault()}
        {onpointerdown}
        {onwheel}
      >
        <span>{label.text}</span>
      </button>
    {:else if label.own}
      {@const { size, action, title, drags } = label.own}
      {#if onModel.open?.id === label.id}
        <div class="label own field" data-label={label.id}>
          {#if size.field !== null}
            <SizeField {size} {onModel} onclose={() => close(label.id)} />
          {:else}
            <div class="why">
              <WhyAnswer
                id={label.id}
                question={{ part: size.part, feature: size.feature, field: size.name }}
                what={`${ownSizeName(size)} ${label.text}`}
                onclose={() => close(label.id)}
              />
            </div>
          {/if}
        </div>
      {:else}
        {@const dragged = onModel.drag?.size.id === label.id}
        <button
          type="button"
          class={['label', 'own', { worked: size.field === null, refused: dragged && onModel.refused }]}
          data-label={label.id}
          data-action={action}
          title={locked ?? title}
          aria-label={title}
          disabled={locked !== null}
          onclick={() => actions.run(action)}
          oncontextmenu={(event) => event.preventDefault()}
          {onpointerdown}
          {onwheel}
        >
          {#if size.field === null}<Icon name="lock" size={12} />{/if}
          <span>{dragged ? ownSizeText(size, onModel.value) : label.text}</span>
        </button>
        {#if drags}
          <!-- The keyboard types the size in its field, so the arrow is for the pointer alone. It has no tooltip, which would cover the number. -->
          <div
            class={['arrow', { dragged }]}
            data-arrow={label.id}
            aria-hidden="true"
            onpointerdown={(event) => (event.button === 0 ? grab(event, label) : onpointerdown(event))}
            onpointermove={pull}
            onpointerup={() => void onModel.release()}
            onpointercancel={() => onModel.leave()}
            oncontextmenu={(event) => event.preventDefault()}
            {onwheel}
          >
            <svg viewBox="0 0 36 20"><path d="M3 7.5h15V2l15 8-15 8v-5.5H3z" /></svg>
          </div>
        {/if}
      {/if}
    {:else}
      <span class={['label', label.kind]} data-label={label.id}>{label.text}</span>
    {/if}
  {/each}
</div>

<style>
  /* Clicks between the signs go to the model. */
  .labels {
    position: absolute;
    inset: 0;
    overflow: hidden;
    pointer-events: none;
  }
  /* An open field stands over the panels it has no room beside. */
  .labels.typed {
    z-index: 1;
  }
  .lines {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }
  g {
    visibility: hidden;
    stroke: var(--accent);
    fill: var(--accent);
  }
  line {
    stroke-width: 1.5;
  }
  circle {
    stroke: none;
  }
  g.warn {
    stroke: var(--warn);
    fill: var(--warn);
  }
  g.fail {
    stroke: var(--bad);
    fill: var(--bad);
  }
  g.away {
    stroke: var(--muted);
    fill: var(--muted);
  }
  .label {
    position: absolute;
    left: 0;
    top: 0;
    visibility: hidden;
    box-sizing: border-box;
  }
  /* The lines carry the same classes, and take no click. */
  .label.name,
  .label.size,
  .label.own {
    max-width: 260px;
    padding: 4px 9px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--panel);
    font-size: 12px;
    line-height: 16px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .label.size {
    border-color: var(--accent);
    color: var(--accent);
    font-variant-numeric: tabular-nums;
  }
  /* The sizes of what is picked: buttons, in the accent colour while a click changes them. */
  .label.own {
    display: flex;
    align-items: center;
    gap: 5px;
    border-color: var(--accent);
    color: var(--accent);
    font-weight: 500;
    font-variant-numeric: tabular-nums;
    cursor: pointer;
    pointer-events: auto;
  }
  .label.own:hover:not(:disabled) {
    background: var(--accent-soft);
  }
  .label.own:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .label.own.worked {
    border-color: var(--border);
    color: var(--muted);
  }
  .label.own.refused {
    border-color: var(--bad);
    color: var(--bad);
  }
  .label.own:disabled {
    cursor: default;
    opacity: 0.6;
  }
  .label.own span {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .label.own.field,
  .label.own.field:hover {
    display: block;
    /* From the start: what is hidden takes no focus. It gets its place before it is drawn. */
    visibility: visible;
    max-width: none;
    padding: 0;
    border-radius: 8px;
    background: var(--panel);
    color: var(--text);
    font-weight: 400;
    box-shadow: var(--elev-2);
    cursor: auto;
  }
  .why {
    box-sizing: border-box;
    width: 260px;
    max-height: 280px;
    padding: 4px;
    overflow-y: auto;
    white-space: normal;
  }
  .arrow {
    position: absolute;
    left: 0;
    top: 0;
    visibility: hidden;
    width: 36px;
    height: 20px;
    cursor: grab;
    pointer-events: auto;
    touch-action: none;
  }
  .arrow svg {
    display: block;
    width: 36px;
    height: 20px;
    fill: var(--accent);
    stroke: var(--panel);
    stroke-width: 1.5;
    stroke-linejoin: round;
  }
  .arrow:hover svg,
  .arrow.dragged svg {
    stroke: var(--accent);
    stroke-width: 2.5;
  }
  .arrow.dragged {
    cursor: grabbing;
  }
  /* Larger to click than the circle it draws. */
  .label.sign {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    padding: 0;
    border: none;
    background: none;
    cursor: pointer;
    pointer-events: auto;
  }
  .quiet .label.sign,
  .quiet .label.own,
  .quiet .arrow {
    pointer-events: none;
  }
  .label.sign span {
    box-sizing: border-box;
    width: 19px;
    height: 19px;
    border: 1.5px solid var(--warn);
    border-radius: 50%;
    background: var(--panel);
    color: var(--warn);
    font-size: 13px;
    font-weight: 700;
    line-height: 16px;
    text-align: center;
  }
  /* Filled, so a failure and a warning differ by more than their colour. */
  .label.sign.fail span {
    border-color: var(--bad);
    background: var(--bad);
    color: var(--panel);
  }
  .label.sign:hover span,
  .label.sign:focus-visible span {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
</style>
