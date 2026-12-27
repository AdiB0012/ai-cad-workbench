// The mocked core's files of a new component (F-403). What they hold is the
// core's own, written to `mock-component-files.json` by a test in
// `crates/acw-app/src/component_files/tests.rs` that fails when the two
// differ: a motor measured from both of its sides, and its datasheet read.
// The rest mirrors crates/acw-app/src/component_files.rs.
import VIEWS from './mock-component-files.json';
import type { ComponentFilesView, Failure } from './types';

const views = VIEWS as unknown as Record<'measured' | 'back' | 'read' | 'back_read' | 'read_alone', ComponentFilesView>;

/** What the user's next pick or drop holds: the two files, one of them, or a file that cannot be taken. */
export type MockFiles = ('step_file' | 'datasheet')[] | { name: string; error: Failure };

/** What becomes of a reading: it ends by itself, waits for `ends`, fails or reaches a limit. */
export type MockReading = 'read' | 'waits' | Failure | NonNullable<NonNullable<ComponentFilesView['datasheet']>['limit']>;

const none = (open: boolean): ComponentFilesView => ({ open, over: false, step_file: null, datasheet: null, refused: null, fields: [], loose: [] });

export class MockComponentFiles {
  /** What the next picks and drops hold. */
  picks: MockFiles = ['step_file', 'datasheet'];
  /** What becomes of the next readings. */
  reading: MockReading = 'read';
  private now = none(false);
  /** A reading found the datasheet's values. They stay while it is read again. */
  private known = false;

  view(): ComponentFilesView {
    return structuredClone(this.now);
  }

  open(open: boolean): void {
    this.now = none(open);
    this.known = false;
  }

  over(over: boolean): void {
    this.now.over = over && this.now.open;
  }

  /** Takes what the user picked or dropped, if the form is open. */
  take(): void {
    if (!this.now.open) return;
    this.now.over = false;
    this.now.refused = null;
    if (!Array.isArray(this.picks)) {
      this.now.refused = structuredClone(this.picks);
      return;
    }
    if (this.picks.includes('step_file')) this.now.step_file = structuredClone(views.read.step_file);
    if (this.picks.includes('datasheet')) {
      this.now.datasheet = { ...structuredClone(views.read.datasheet!), state: 'waiting', read_by: null, found: 0 };
      this.known = false;
    }
    this.fill();
  }

  remove(which: 'step_file' | 'datasheet'): void {
    this.now[which] = null;
    if (which === 'datasheet') this.known = false;
    this.fill();
  }

  side(side: number): void {
    if (this.now.step_file) this.now.step_file.side = side;
    this.fill();
  }

  /** The assistant starts, as `model`; answers why it cannot, or `null`. */
  start(model: string | null): Failure | null {
    if (!this.now.datasheet) return { code: 'component_no_datasheet', detail: 'no datasheet waits to be read' };
    if (model === null) return { code: 'no_model', detail: 'no model is connected' };
    Object.assign(this.now.datasheet, { state: 'reading', read_by: model, found: 0, error: null, limit: null });
    return null;
  }

  /** The reading ends as scripted, unless it waits or was stopped. */
  ends(how: MockReading = this.reading): void {
    const sheet = this.now.datasheet;
    if (sheet?.state !== 'reading' || how === 'waits') return;
    this.known ||= how === 'read';
    sheet.found = this.found();
    if (how === 'read') sheet.state = 'read';
    else if ('code' in how) Object.assign(sheet, { state: 'failed', error: how });
    else Object.assign(sheet, { state: 'limit', limit: how });
    this.fill();
  }

  stop(): void {
    if (this.now.datasheet?.state === 'reading') Object.assign(this.now.datasheet, { state: 'stopped', found: this.found() });
  }

  private found(): number {
    return this.known ? views.read.datasheet!.found : 0;
  }

  private fill(): void {
    const { step_file: step } = this.now;
    const read = this.known;
    const from = step ? (step.side === 0 ? (read ? views.read : views.measured) : read ? views.back_read : views.back) : read ? views.read_alone : null;
    this.now.fields = structuredClone(from?.fields ?? []);
    this.now.loose = structuredClone(from?.loose ?? []);
  }
}
