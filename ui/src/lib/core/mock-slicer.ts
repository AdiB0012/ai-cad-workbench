// The slicer slice for the mock core (F-509): the slicers of a mocked
// computer, the user's pick, and which one opens a part. The rules mirror
// `crates/acw-app/src/outside.rs`, so the UI can be tested without the core.
import type { ChosenSlicer, Failure, SlicerApp, SlicerInUse } from './types';

/** The slicers the app knows, in the order it prefers them until the user picks one. */
const NAMES: Record<SlicerApp, string> = {
  bambustudio: 'Bambu Studio',
  orcaslicer: 'OrcaSlicer',
  prusaslicer: 'PrusaSlicer',
};

/** The threshold angle to set for supports, as the core works it out from the checks' limit of 45 degrees. */
export const SUPPORT_ANGLE_DEG = 44;

/** A program the user points at: its path, and why it cannot be used, if it cannot. */
export interface MockProgram {
  path: string;
  name: string;
  problem: ChosenSlicer['problem'];
}

export class MockSlicer {
  /** The slicers installed on this computer; the core sees a change with its next look. */
  installed: SlicerApp[] = ['bambustudio'];
  /** What the next pick in the system's file picker returns; `null` cancels it. */
  picks: MockProgram | null = null;
  /** Whether a slicer starts when the app opens a part in it. */
  starts = true;
  /** Whether Bambu Connect is installed on this computer; the core sees a change with its next look (F-807). */
  connect = true;
  private hasConnect = true;
  private found: SlicerApp[] = ['bambustudio'];
  private choice: SlicerApp | MockProgram | null = null;

  /** The core looks at its start, at the user's request, and before it opens a part. */
  look(): void {
    this.hasConnect = this.connect;
    this.found = (Object.keys(NAMES) as SlicerApp[]).filter((app) => this.installed.includes(app));
  }

  use(app: SlicerApp): Failure | null {
    if (!this.found.includes(app)) return { code: 'not_a_slicer', detail: `${NAMES[app]} was not found on this computer` };
    this.choice = app;
    return null;
  }

  /** The user's answer in the file picker: `null` when they close it. */
  pick(): Failure | 'picked' | null {
    const program = this.picks;
    if (program === null) return null;
    if (program.problem === 'missing') return { code: 'not_a_slicer', detail: 'the program is not there any more' };
    if (program.problem !== null) return { code: 'not_a_slicer', detail: 'it is not a program file' };
    this.choice = program;
    return 'picked';
  }

  /** Opens a part's file: the slicer's name, or why none opened it. */
  open(): { slicer: string } | { why: string } {
    this.look();
    const slicer = this.view().in_use;
    if (slicer === null) return { why: 'no slicer was found on this computer' };
    return this.starts ? { slicer } : { why: `${slicer} did not start: permission denied` };
  }

  /** Hands a sliced plate to Bambu Connect: its name, or why it did not get it. */
  send(): { to: string } | { why: string } {
    this.look();
    return this.hasConnect ? { to: 'Bambu Connect' } : { why: 'Bambu Connect was not found on this computer' };
  }

  view(): SlicerInUse {
    const found = this.found.map((app) => ({ app, name: NAMES[app] }));
    const chosen = this.chosen();
    const works = chosen !== null && chosen.problem === null;
    return { looked: true, found, chosen, in_use: works ? chosen.name : (found[0]?.name ?? null), connect: this.hasConnect, support_angle_deg: SUPPORT_ANGLE_DEG };
  }

  private chosen(): ChosenSlicer | null {
    const choice = this.choice;
    if (choice === null) return null;
    if (typeof choice === 'string') {
      return { app: choice, name: NAMES[choice], program: null, problem: this.found.includes(choice) ? null : 'missing' };
    }
    return { app: null, name: choice.problem ? '' : choice.name, program: choice.path, problem: choice.problem };
  }
}
