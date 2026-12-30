// Which failures mean that something broke, so that a problem report helps
// (F-121). What the app refuses, such as a message when the month's budget
// is used up, says what to do instead, and nothing is broken (F-900).

import type { ToolError } from './core/types';

/** The codes of commands the app refused, each for an input or a state of the user's own. */
export const REFUSED = [
  // The view and the selection.
  'nothing_shown',
  'not_shown',
  'no_name',
  'edge_unnamed',
  // Undo, fixes and what waits for a decision.
  'edit_refused',
  'nothing_to_undo',
  'nothing_to_redo',
  'step_gone',
  'part_gone',
  // A print that went wrong, and its photo.
  'no_print_failure',
  'photo_kind',
  'photo_missing',
  'program_at_work',
  // A component swapped for another (F-405).
  'no_component',
  'no_swap',
  'stale',
  'no_fix',
  'no_failure',
  'fix_waiting',
  'optimize_waiting',
  'no_optimization',
  'version_waiting',
  'version_name',
  'version_held',
  'no_comparison',
  'review_waiting',
  'no_review',
  'no_correction',
  'confirmation_waiting',
  'no_confirmation',
  'recovery_waiting',
  'no_recovery',
  'must_restore',
  // A project that does not open may be a damaged one, so that is not here.
  'no_project',
  'not_empty',
  // The assistant.
  'no_model',
  // F-310: a program from outside left, or none can connect.
  'program_left',
  'clients_off',
  'model_invalid',
  'local_only',
  'turn_running',
  'empty_message',
  'no_questions',
  'answers_mismatch',
  'plan_invalid',
  'no_plan',
  'no_offer',
  'no_decision',
  'budget_reached',
  'context_too_small',
  'no_chat',
  'image_too_large',
  'not_an_image',
  'too_many_images',
  'no_image',
  'no_image_input',
  // A file to import that cannot come in as it is.
  'import_unreadable',
  'import_bytes',
  'import_kind',
  'import_broken',
  'import_pixels',
  'import_empty',
  'import_faces',
  'import_curves',
  'import_binary',
  'import_size',
  'import_slow',
  // Values typed into the settings and the libraries.
  'limits_invalid',
  'budget_invalid',
  'price_invalid',
  'key_invalid',
  'material_invalid',
  'material_builtin',
  'printer_invalid',
  'printer_builtin',
  'component_invalid',
  'component_builtin',
  'calibration_invalid',
  'calibration_order',
  'calibration_peg_loose',
  'calibration_peg_tight',
  'calibration_pin_loose',
  'calibration_pin_tight',
  'not_a_slicer',
  'slicer_missing',
  'preset_missing',
  'layout_file',
  'layout_unknown',
];

/** What a tool answers when the kernel or its process failed, and not the input. */
const FAILED = ['KERNEL_FAILED', 'WORKER_CRASHED', 'LIMIT_EXCEEDED'];

/** Whether a refused edit failed at the geometry and not at its input. */
export function kernelBroke(error: ToolError): boolean {
  return FAILED.includes(error.code);
}

/** Whether something broke. A code nobody listed counts as broken, so a new failure offers the report. */
export function broke(code: string): boolean {
  return !REFUSED.includes(code);
}
