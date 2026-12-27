// The problem report for the mock core (F-121), with made-up texts in the
// shape that `crates/acw-app/src/problem_report.rs` writes, and the notice
// on how the last run ended, so the UI can be tested without the core.
import type { Failure, LastRunView, ReportProject, ReportView, SavedReport, WindowInfo } from './types';

/** How a project's part of the report looks while the project `name` is open. */
function projectPart(name: string): ReportProject {
  return {
    name,
    files: ['assembly/layout.json', 'intent.jsonl', 'parts/motor_mount.json', 'parts/motor_mount.py', 'project.toml', 'targets.lock'],
    bytes: 21_480,
    left_out: ['reference/side_view.png'],
  };
}

function problemText(window: WindowInfo, project: string | null): string {
  return `AI CAD Workbench: problem report of 2026-12-23T16:20:05Z
The user read this report and saved it; the app sent nothing. Keys, codes, names in paths and what was written in words are taken out.

App
  AI CAD Workbench 0.1.0, release build
  the window was ready after 640 ms

System
  Windows 10.0.26200.7462, windows x86_64
  browser engine 143.0.3650.96
  graphics: ANGLE (AMD, AMD Radeon RX 6700 XT, D3D11)
  window ${window.width} x ${window.height} at scale ${window.scale}, language ${window.language}

Geometry worker
  running, process 9312
  starts: 2, failures in a row: 0
  kernel: OCCT 7.9.3

Geometry worker of the print checks
  running, process 9344
  starts: 1, failures in a row: 0

Settings
  model: Claude API, claude-sonnet-5-5
  local-only mode: off

Project
  ${project === null ? 'none open' : 'open: 1 part, revision 0'}
`;
}

const ERRORS = `2026-12-23T16:19:41Z geometry worker: crashed (exit code 0xC0000005) during rebuild_part
    Windows fatal exception: access violation
    Current thread 0x00002b64 (most recent call first):
      File "[path]\\acw_geometry\\blends.py", line 118 in fillet
      File "[path]\\acw_geometry\\rebuild.py", line 402 in _run
2026-12-23T16:19:41Z window: edit_call failed: io: [path]
`;

const CALLS = `{"at":"2026-12-23T16:18:02Z","who":"user","did":"set_parameter@1","input":{"name":"thickness","expression":"4 mm"},"ok":true}
{"at":"2026-12-23T16:19:40Z","who":"assistant","did":"add_fillet@1","input":{"part":"motor_mount","radius":"1.5 mm","intent":"[24 characters]"},"ok":false,"error":{"code":"WORKER_CRASHED","message":"the geometry worker stopped"}}
`;

/** Far longer than the dialog, as a real log is. */
const GEOMETRY = `2026-12-23T16:15:10Z geometry worker 0.1.0 starts, process 9120
${Array.from({ length: 600 }, (_, n) => `  line ${n + 1} of what the kernel wrote`).join('\n')}
2026-12-23T16:19:42Z geometry worker 0.1.0 starts, process 9312
`;

export class MockProblems {
  lastRun: LastRunView | null = null;
  /** What the next save answers: the file's size, `null` for a cancelled dialog, or a failure. */
  saves: SavedReport | null | Failure = { bytes: 5120 };
  /** Whether the keychain said which keys to look for. */
  keysChecked = true;
  private saved = false;
  private made = false;

  report(window: WindowInfo, project: string | null): ReportView {
    this.made = true;
    return {
      files: [
        { name: 'problem.txt', text: problemText(window, project) },
        { name: 'errors.txt', text: ERRORS },
        { name: 'calls.txt', text: CALLS },
        { name: 'geometry.txt', text: GEOMETRY },
      ],
      project: project === null ? null : projectPart(project),
      keys_checked: this.keysChecked,
    };
  }

  save(): SavedReport | null | Failure {
    if (!this.made) return { code: 'no_report', detail: 'no report was made in this session' };
    if (this.saves !== null && !('code' in this.saves)) this.saved = true;
    return this.saves;
  }

  /** Why the saved report cannot be shown in its folder, or `null`. */
  show(): Failure | null {
    return this.saved ? null : { code: 'no_report', detail: 'no report was saved in this session' };
  }
}
