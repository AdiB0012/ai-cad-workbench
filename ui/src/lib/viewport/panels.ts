// Where the panels over the view stand, so that nothing the view draws of
// itself, such as a label or the handle of the cut, lies under one.
import type { Rect } from './label-places';

/** What the user sees of `el`: a frame that draws nothing and lets clicks through, such as the row around a tool bar, is only what stands in it, and nothing while it is empty. */
function drawn(el: Element): Element[] {
  const { pointerEvents, backgroundColor } = getComputedStyle(el);
  const frame = pointerEvents === 'none' && backgroundColor === 'rgba(0, 0, 0, 0)' && (el.children.length > 0 || (el instanceof HTMLElement && !el.textContent));
  return frame ? [...el.children].flatMap(drawn) : [el];
}

/** The panels over the canvas beside `layer`, in its coordinates. One that `besides` answers true for is left out. */
export function panelsAround(layer: HTMLElement, besides: (el: Element) => boolean = () => false): Rect[] {
  const { left, top } = layer.getBoundingClientRect();
  const beside = [...(layer.parentElement?.children ?? [])].filter((el) => el !== layer && !(el instanceof HTMLCanvasElement) && !besides(el));
  const boxes = beside.flatMap(drawn).map((el) => el.getBoundingClientRect());
  return boxes.filter((r) => r.width > 0 && r.height > 0).map((r) => ({ left: r.left - left, top: r.top - top, width: r.width, height: r.height }));
}
