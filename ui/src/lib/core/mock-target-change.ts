// What a change of target did, for the mocked core (F-805), as the core's
// target_change.rs lists it. The mock checks every part at once, so each
// part's new status is there with the change; the core fills it in as the
// checks end.
import { changedSizes, fitSource, mockPoints, type Calibrated, type DefaultOf, type Library, type Pins } from './mock-calibration';
import { drawnSizes, tableOf, type MockFeedback } from './mock-feedback';
import { isFinding, mockVersion } from './mock-lifecycle';
import { bestChange } from './mock-orientation';
import type { CheckChange, MadeFor, ParameterView, PartChecks, PartView, RetargetedPart, Standing, TargetChangeView, TargetGroup } from './types';

/** What the window showed of the committed model at a revision. */
export interface ShownModel {
  revision: number;
  model: Calibrated & { parameters: ParameterView[]; feedback?: MockFeedback };
  checks: PartChecks[];
}

/** The values a part is made for: a target's name alone says nothing. */
function values(made: MadeFor | null, { pins = {} }: Calibrated): string {
  return JSON.stringify(made && [made.target ?? made.error, pins[made.name] ?? null]);
}

/** The parts both models have whose target holds other values. */
export function retargeted(was: Calibrated, now: Calibrated): PartView[] {
  return now.parts.filter((part) => {
    const before = was.parts.find((p) => p.id === part.id);
    return before !== undefined && !part.not_printed && values(before.made_for, was) !== values(part.made_for, now);
  });
}

function standing({ lifecycle: { status, failures, warnings, accepted, failed, outdated } }: PartView): Standing {
  return { status, failures, warnings, accepted, failed, outdated };
}

function checkChanges(was: PartChecks | undefined, now: PartChecks | undefined): CheckChange[] {
  const names = new Set([...(was?.results ?? []), ...(now?.results ?? [])].map((r) => r.check));
  return [...names].flatMap((check) => {
    const before = was?.results.find((r) => r.check === check)?.status ?? null;
    const after = now?.results.find((r) => r.check === check) ?? null;
    if (!after && !now?.not_checked.some((n) => n.check === check)) return [];
    if (before === (after?.status ?? null) || (before === null && !(after && isFinding(after.status)))) return [];
    return [{ check, was: before, now: after }];
  });
}

/** Why a check has no result, unless that is how it was before and the new target did not have it tried again. */
function newError(was: PartChecks | undefined, now: PartChecks | undefined): RetargetedPart['error'] {
  const error = now?.error ?? null;
  const same = JSON.stringify(was?.error ?? null) === JSON.stringify(error);
  return error && same && !['worker_failed', 'rebuild_stopped'].includes(error.code) ? null : error;
}

function kindOf(was: MadeFor | null, now: MadeFor | null): TargetGroup['kind'] {
  const choices = (made: MadeFor | null) => JSON.stringify(made?.target && { ...made.target, calibrated: null });
  if (!was?.target || !now?.target || choices(was) !== choices(now)) return 'target';
  return 'fit_table';
}

/** The version `part` has in `model` on the fit table its target pins in `pins` (AD-14). */
function versionOn(part: PartView, { parameters, feedback }: ShownModel['model'], pins: Pins, defaultOf: DefaultOf): string {
  const points = mockPoints(part, tableOf(part.made_for, pins, defaultOf), feedback?.corrections ?? {});
  return mockVersion(part, parameters, drawnSizes(points));
}

/** The list of what the change from `was` to `now` did, or `null` when each part is made for the same. */
export function mockTargetChange(was: ShownModel, now: ShownModel, defaultOf: DefaultOf, library: Library): TargetChangeView | null {
  const groups = new Map<string, TargetGroup>();
  const sizes = changedSizes(was.model, now.model, defaultOf, now.model.feedback?.corrections ?? {});
  const [oldPins, pins] = [was.model.pins ?? {}, now.model.pins ?? {}];
  for (const part of retargeted(was.model, now.model)) {
    const before = was.model.parts.find((p) => p.id === part.id)!;
    const [old, current] = [was.checks, now.checks].map((all) => all.find((c) => c.part === part.id));
    const [from, to] = [standing(before), standing(part)];
    const change: RetargetedPart = {
      part: part.id,
      before: from,
      after: to,
      status_changed: JSON.stringify(from) !== JSON.stringify(to),
      checks: checkChanges(old, current),
      error: newError(old, current),
      edited:
        versionOn(before, was.model, oldPins, defaultOf) !==
        versionOn({ ...part, made_for: before.made_for }, now.model, oldPins, defaultOf),
      sizes: sizes.filter((s) => s.part === part.id),
      best: bestChange(old?.orientation, current?.orientation),
    };
    const key = `${values(before.made_for, was.model)} ${values(part.made_for, now.model)}`;
    const group = groups.get(key);
    if (group) {
      group.parts.push(change);
      continue;
    }
    const kind = kindOf(before.made_for, part.made_for);
    const source = (made: MadeFor | null, all: Pins) => (made?.target ? fitSource(made.target, all[made.name], library) : '');
    const fits = kind === 'fit_table' ? { was: source(before.made_for, oldPins), now: source(part.made_for, pins) } : null;
    groups.set(key, { kind, was: before.made_for, now: part.made_for, fits, parts: [change] });
  }
  return groups.size > 0 ? structuredClone({ revision: now.revision, groups: [...groups.values()] }) : null;
}
