// The slicing slice for the mock core (F-510): what a slicer says of each
// part, and what filament costs. The rules mirror
// `crates/acw-app/src/slicing.rs`, so the UI can be tested without the core.
// The numbers follow the part's estimated mass, so a thicker wall takes
// longer and weighs more; they are made up, the same each run.
import { supportFor } from '../analyze';
import { SUPPORT_ANGLE_DEG } from './mock-slicer';
import type { BuildPlateView, Failure, MaterialsView, NotSliced, PartChecks, PartSlicing, PartView, PlateSlicing, SlicedPart, SlicerApp, SlicerInUse, SlicingView, TargetView, TestPieceSlicing, Weight } from './types';

/** What every print takes before the first layer, and each gram after it, in seconds. */
const START_S = 330;
const GRAM_S = 190;
/** What the support of a part that needs some weighs, in grams, and its density. */
const SUPPORT_G = 2.4;
const PLA_G_PER_CM3 = 1.26;
const MAX_PRICE = 1_000_000;

export class MockSlicing {
  on = true;
  currency = 'EUR';
  prices: Record<string, number> = {};
  /** Whether each part waits for the slicer, as while it runs. */
  waits = false;
  /** Why the slicer gives no numbers for any part, or `null` while it does. */
  fails: NotSliced | null = null;
  /** Whether the slicer puts no supports where some are needed. */
  leavesBare = false;

  /** Keeps what a kilogram of `material` costs, or says why not. */
  price(materials: MaterialsView, material: string, perKg: number | null, currency: string): Failure | null {
    if (!materials.materials.some((m) => m.id === material)) return { code: 'material_unknown', detail: `there is no material "${material}"` };
    if (!/^[A-Z]{3}$/.test(currency)) return { code: 'price_invalid', detail: 'a currency is a code of three letters, such as EUR' };
    if (perKg !== null && !(perKg >= 0 && perKg <= MAX_PRICE)) {
      return { code: 'price_invalid', detail: `a kilogram takes a price of 0 to ${MAX_PRICE}` };
    }
    const { [material]: _, ...others } = this.prices;
    this.prices = perKg === null ? others : { ...others, [material]: perKg };
    this.currency = currency;
    return null;
  }

  /** Lets go of the prices of materials that are gone. */
  keep({ materials }: MaterialsView): void {
    this.prices = Object.fromEntries(Object.entries(this.prices).filter(([id]) => materials.some((m) => m.id === id)));
  }

  /** The slice for `parts`, each with its estimated mass, for the build plates they lie on, and for the test piece whose form is open (F-513). */
  view(parts: { part: PartView; weight: Weight | null }[], checks: PartChecks[], slicers: SlicerInUse, on: BuildPlateView[] = [], trying: { target: TargetView; mass_g: number } | null = null): SlicingView {
    const app = slicers.found.find((s) => s.name === slicers.in_use)?.app ?? slicers.found[0]?.app;
    const rows = this.on && app ? parts.flatMap(({ part, weight }) => this.row(part, weight, checks.find((c) => c.part === part.id), app)) : [];
    const plates = this.on && app ? on.filter((plate) => plate.printable).map((plate) => this.plate(plate, parts, app)) : [];
    const test_piece = this.on && app && trying ? this.testPiece(trying, app) : null;
    return { on: this.on, currency: this.currency, prices: { ...this.prices }, parts: rows, plates, test_piece };
  }

  /** The job of the print dialog for what is made for `target` and weighs `mass_g`, or why there is none (F-807). `null` while the slicer works. */
  job(target: TargetView, mass_g: number, supports: boolean, slicers: SlicerInUse): SlicedPart | NotSliced | null {
    // PrusaSlicer writes no file that Bambu Connect takes.
    const app = slicers.found.find((s) => s.app !== 'prusaslicer')?.app;
    if (!app) return { code: 'no_slicer', slicer: null, detail: null };
    if (this.fails) return structuredClone(this.fails);
    return this.waits ? null : this.numbers(target, mass_g, supports, app);
  }

  private testPiece({ target, mass_g }: { target: TargetView; mass_g: number }, app: SlicerApp): TestPieceSlicing {
    const waiting = { supports: false, sliced: null, not_sliced: null };
    if (this.fails) return { ...waiting, not_sliced: structuredClone(this.fails) };
    return this.waits ? waiting : { ...waiting, sliced: this.numbers(target, mass_g, false, app) };
  }

  /** What the slicer says of all pieces of a build plate together (F-511). */
  private plate({ number, supports, pieces, target }: BuildPlateView, parts: { part: PartView; weight: Weight | null }[], app: SlicerApp): PlateSlicing {
    const waiting = { plate: number, supports: supports === true, sliced: null, not_sliced: null };
    if (this.fails) return { ...waiting, not_sliced: structuredClone(this.fails) };
    if (this.waits || supports === null) return waiting;
    const mass = pieces.reduce((sum, piece) => sum + (parts.find(({ part }) => part.id === piece.part)?.weight?.mass_g ?? 0), 0);
    return { ...waiting, sliced: this.numbers(target, mass, supports, app) };
  }

  private numbers(target: TargetView, mass_g: number, supports: boolean, app: SlicerApp): SlicedPart {
    const support_grams = supports && !this.leavesBare ? SUPPORT_G : 0;
    const grams = mass_g + support_grams;
    const price = this.prices[target.material.id];
    return {
      time_s: Math.round(START_S + GRAM_S * grams),
      grams,
      support_grams,
      support_cm3: support_grams / PLA_G_PER_CM3,
      profile: {
        slicer: app,
        printer: `${target.printer.name} ${target.nozzle_mm} nozzle`,
        process: '0.20mm Standard @BBL X1C',
        filament: `Bambu ${target.material.name} Basic @BBL X1C`,
        layer_height_mm: 0.2,
        adjusted: false,
        support_angle_deg: supports ? SUPPORT_ANGLE_DEG : null,
      },
      cost: price === undefined ? null : { amount: (price * grams) / 1000, currency: this.currency },
    };
  }

  /** What the slicer says of one part; nothing of one it does not get. */
  row(part: PartView, weight: Weight | null, checks: PartChecks | undefined, app: SlicerApp): PartSlicing[] {
    const target = part.made_for?.target;
    if (!target || !checks) return [];
    const support = supportFor(checks);
    const supports = (support ?? []).length > 0;
    const waiting = { part: part.id, supports, sliced: null, not_sliced: null };
    if (checks.state === 'checking') return [waiting];
    if (checks.state !== 'checked' || checks.error || !weight) return [];
    if (checks.results.some((r) => r.check === 'build_volume' && r.status === 'fail')) {
      return [{ ...waiting, not_sliced: { code: 'too_big', slicer: null, detail: null } }];
    }
    if (this.fails) return [{ ...waiting, not_sliced: structuredClone(this.fails) }];
    if (this.waits) return [waiting];
    return [{ ...waiting, sliced: this.numbers(target, weight.mass_g, supports, app) }];
  }
}
