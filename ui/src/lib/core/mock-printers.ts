// The printers slice and the slicer presets for the mock core (F-500). The
// printers of a first start are the core's own, written to
// `mock-printers.json` by a test in `crates/acw-app/tests/printers.rs` that
// fails when the two differ. The slicers and their presets are made up. The
// rest mirrors `crates/acw-app/src/printers.rs`, so the UI can be tested
// without the core.
import DEFAULTS from './mock-printers.json';
import type { Failure, PresetView, PrinterProfile, PrinterView, PrintersView, Slicer, SlicerView } from './types';

const BUILT_IN = DEFAULTS as PrintersView;

/** The profile an import of a made-up preset gives, `height` mm tall. */
export function mockProfile(
  slicer: Slicer,
  preset: string,
  vendor: string,
  [x, y, height]: [number, number, number],
  nozzle: Omit<PrinterProfile['nozzles'][number], 'included'>,
): PrinterProfile {
  return {
    id: 'user-suggested',
    name: preset,
    vendor,
    fit_printer: 'bambu-lab-p1s',
    build_volume: { x_mm: x, y_mm: y, z_mm: height },
    usable: { x_mm: x, y_mm: y, height_mm: height, edge_margin_mm: 0, exclusion_zones: [] },
    nozzles: [{ ...nozzle, included: true }],
    plates: [{ id: 'standard', name: 'Standard plate', included: true }],
    imported: { slicer, preset },
  };
}

function found(own: boolean, profile: PrinterProfile): PresetView {
  return { preset: profile.name, own, vendor: profile.vendor, profile, refusal: null };
}

/** The slicers of a mocked computer that has both. */
export function mockSlicers(): SlicerView[] {
  return [
    {
      slicer: 'orcaslicer',
      name: 'OrcaSlicer',
      presets: [
        found(
          true,
          mockProfile('orcaslicer', 'Workshop Ender', 'Acme', [220, 220, 245], {
            diameter_mm: 0.4,
            material: 'brass',
            min_layer_mm: 0.08,
            max_layer_mm: 0.32,
          }),
        ),
        found(
          false,
          mockProfile('orcaslicer', 'Acme One 0.4 nozzle', 'Acme', [300, 300, 340.5], {
            diameter_mm: 0.4,
            material: 'unknown',
            min_layer_mm: 0.08,
            max_layer_mm: 0.28,
          }),
        ),
        { preset: 'Acme Delta 0.4 nozzle', own: false, vendor: 'Acme', profile: null, refusal: { kind: 'bed_shape' } },
      ],
      problems: [],
    },
    {
      slicer: 'prusaslicer',
      name: 'PrusaSlicer',
      presets: [
        found(
          false,
          mockProfile('prusaslicer', 'Beta Mini 0.25 nozzle', 'Beta', [180, 180, 180], {
            diameter_mm: 0.25,
            material: 'unknown',
            min_layer_mm: 0.05,
            max_layer_mm: 0.15,
          }),
        ),
        { preset: 'Beta Glow', own: false, vendor: 'Beta', profile: null, refusal: { kind: 'resin' } },
      ],
      problems: [{ file: 'printer/Old.ini', detail: 'the file is not UTF-8 text' }],
    },
  ];
}

/** The printers and the library that keeps the imported ones, as the core has them. */
export class MockPrinters {
  slicers: SlicerView[] = mockSlicers();
  private imported: PrinterView[] = [];
  private picked: string | null = null;
  private closed: Failure | null = null;

  view(): PrintersView {
    const imported = this.closed
      ? []
      : [...this.imported].sort((a, b) => (a.profile?.name ?? a.id).localeCompare(b.profile?.name ?? b.id));
    const printers = structuredClone([...BUILT_IN.printers, ...imported]);
    return {
      printers,
      default: printers.some((p) => p.id === this.picked && p.profile) ? (this.picked ?? '') : BUILT_IN.default,
      editable: this.closed === null,
      error: this.closed && {
        code: 'library',
        detail: `the imported printers cannot be read: ${this.closed.detail}`,
      },
    };
  }

  /** The library cannot be opened, or with `null` it can again. */
  close(failure: Failure | null): void {
    this.closed = failure;
  }

  /** Keeps the preset's printer and answers its id, or why not. A preset imported before keeps its id. */
  import(slicer: Slicer, preset: string): string | Failure {
    const installed = this.slicers.find((s) => s.slicer === slicer);
    if (!installed) return { code: 'slicer_missing', detail: `${slicer} is not installed` };
    const found = installed.presets.find((p) => p.preset === preset);
    if (!found) {
      return { code: 'preset_missing', detail: `${installed.name} has no printer preset named "${preset}"` };
    }
    if (!found.profile) return { code: 'preset_refused', detail: `${preset}: ${found.refusal?.kind ?? ''}` };
    const closed = this.unavailable();
    if (closed) return closed;
    const before = this.imported.find(
      (p) => p.profile?.imported?.slicer === slicer && p.profile.imported.preset === preset,
    );
    // NF-12: as in the core, a new id names the slicer, never the preset.
    const id = before?.id ?? this.newId(installed.name);
    this.imported = [
      ...this.imported.filter((p) => p.id !== id),
      { id, origin: 'imported', profile: { ...structuredClone(found.profile), id }, error: null },
    ];
    return id;
  }

  /** Puts a printer in the library whose row cannot be read. */
  break(id: string, error: string): void {
    this.imported = [...this.imported, { id, origin: 'imported', profile: null, error }];
  }

  remove(id: string): Failure | null {
    if (BUILT_IN.printers.some((p) => p.id === id)) {
      return { code: 'printer_builtin', detail: `${id} is a built-in printer` };
    }
    if (!this.imported.some((p) => p.id === id)) return unknown(id);
    const closed = this.unavailable();
    if (closed) return closed;
    this.imported = this.imported.filter((p) => p.id !== id);
    if (this.picked === id) this.picked = null;
    return null;
  }

  setDefault(id: string): Failure | null {
    if (!this.view().printers.some((p) => p.id === id && p.profile)) return unknown(id);
    this.picked = id;
    return null;
  }

  private newId(name: string): string {
    const words = name.toLowerCase().match(/[a-z0-9]+/g) ?? ['printer'];
    const base = `user-${words.join('-')}`;
    let id = base;
    for (let n = 2; this.imported.some((p) => p.id === id); n += 1) id = `${base}-${n}`;
    return id;
  }

  private unavailable(): Failure | null {
    return this.closed
      ? {
          code: 'library_unavailable',
          detail: `the library database cannot keep printers: ${this.closed.detail}`,
        }
      : null;
  }
}

function unknown(id: string): Failure {
  return { code: 'printer_unknown', detail: `no printer has the id "${id}"` };
}
