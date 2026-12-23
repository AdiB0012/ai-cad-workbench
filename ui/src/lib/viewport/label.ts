// Names in the viewport: a text on a small plate that keeps its size on the
// screen and lies over the model, for the skeleton (F-117) and the print
// plate (F-801).
import { CanvasTexture, type Group, LineSegments, type Material, Mesh, Sprite, SpriteMaterial, SRGBColorSpace } from 'three';

/** A name's height on the screen, in CSS pixels, and how sharp it is drawn. */
const LABEL_PX = 12;
const LABEL_SCALE = 3;

/** How large one CSS pixel is at 1 mm from a camera that sees `fov` degrees on a screen `height` CSS pixels high. */
export function pixelAt(height: number, fov: number): number {
  return (2 * Math.tan((fov * Math.PI) / 360)) / height;
}

/**
 * `text` as a picture that keeps its size on the screen, or `null` where
 * nothing can draw it. `behind` is the colour of the plate it stands on,
 * `pixel` what {@link pixelAt} says. It stands beside its point, or with
 * `centred` over it.
 */
export function nameSprite(text: string, color: string, behind: string, pixel: number, centred = false): Sprite | null {
  if (typeof document === 'undefined') return null;
  const canvas = document.createElement('canvas');
  const context = canvas.getContext('2d');
  if (!context) return null;
  const font = `500 ${LABEL_PX * LABEL_SCALE}px "Segoe UI", system-ui, sans-serif`;
  context.font = font;
  const height = Math.ceil(LABEL_PX * LABEL_SCALE * 1.5);
  const margin = 4 * LABEL_SCALE;
  canvas.width = Math.ceil(context.measureText(text).width) + 2 * margin;
  canvas.height = height;
  // Sizing the canvas cleared its state.
  context.font = font;
  context.globalAlpha = 0.8;
  context.fillStyle = behind;
  context.beginPath();
  context.roundRect(0, 0, canvas.width, height, margin);
  context.fill();
  context.globalAlpha = 1;
  context.fillStyle = color;
  context.textBaseline = 'middle';
  context.fillText(text, margin, height / 2);
  const map = new CanvasTexture(canvas);
  map.colorSpace = SRGBColorSpace;
  const material = new SpriteMaterial({ map, depthTest: false, depthWrite: false, sizeAttenuation: false });
  const sprite = new Sprite(material);
  sprite.scale.set((canvas.width / LABEL_SCALE) * pixel, (height / LABEL_SCALE) * pixel, 1);
  // Beside the end of its line, not over it.
  if (!centred) sprite.center.set(-6 / (canvas.width / LABEL_SCALE), 0.5);
  return sprite;
}

/** Empties `group` and frees what it drew. */
export function clearDrawn(group: Group): void {
  group.traverse((object) => {
    if (object instanceof Sprite) {
      object.material.map?.dispose();
      object.material.dispose();
    } else if (object instanceof LineSegments || object instanceof Mesh) {
      object.geometry.dispose();
      (object.material as Material).dispose();
    }
  });
  group.clear();
}
