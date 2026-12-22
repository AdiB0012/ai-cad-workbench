// The mocked core's part lifecycle (F-900): the rules of
// crates/acw-core/src/lifecycle.rs, on a stand-in for the part's version.
// The mock runs no checks and records no prints yet; a mock project names
// the ones it starts with, on the parts as they open.
import type { InputValue, Lifecycle, ParameterView, PartMesh, PartView } from './types';

/** What the mocked core knows of a project's checks and prints, by part and version. */
export interface MockLifecycleFacts {
  /** The versions of each part that have a print recorded. */
  prints: Map<string, Set<string>>;
  /** The findings of each part's checks, on the version they ran on; 0 means every check passed. */
  checks: Map<string, { version: string; warnings: number }>;
}

export function noLifecycleFacts(): MockLifecycleFacts {
  return { prints: new Map(), checks: new Map() };
}

/** What every part starts with until the mocked core derives its own. */
export const MOCK_MODELED: Lifecycle = { status: 'modeled', warnings: 0, failed: false, outdated: false };

/**
 * A stand-in for a part's version (AD-14): its features as a rebuild reads
 * them, with each expression resolved. An edit to a parameter the part does
 * not use, an alias or an intent leaves it as it was.
 */
export function mockVersion(part: PartView, parameters: ParameterView[]): string {
  const resolve = (value: InputValue): InputValue => {
    if (Array.isArray(value)) return value.map(resolve);
    if (typeof value !== 'object' || value === null) return value;
    if ('expr' in value && typeof value.expr === 'string') {
      return parameters.find((p) => p.name === value.expr)?.value ?? null;
    }
    return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, resolve(v as InputValue)]));
  };
  const features = part.features.filter((f) => !f.suppressed).map((f) => [f.id, f.kind, resolve(f.inputs)]);
  return JSON.stringify([part.id, features]);
}

/** The facts a mock project starts with: `printed` parts have a print, `findings` count each part's warnings. */
export function openingFacts(
  parts: PartView[],
  parameters: ParameterView[],
  printed: string[] = [],
  findings: Record<string, number> = {},
): MockLifecycleFacts {
  const facts = noLifecycleFacts();
  for (const part of parts) {
    const version = mockVersion(part, parameters);
    if (printed.includes(part.id)) facts.prints.set(part.id, new Set([version]));
    if (part.id in findings) facts.checks.set(part.id, { version, warnings: findings[part.id] ?? 0 });
  }
  return facts;
}

/** The part's lifecycle, as the core derives it. */
export function mockLifecycle(
  part: PartView,
  mesh: PartMesh | undefined,
  parameters: ParameterView[],
  facts: MockLifecycleFacts,
): Lifecycle {
  const version = mockVersion(part, parameters);
  const prints = facts.prints.get(part.id) ?? new Set<string>();
  const printed = prints.has(version);
  const check = facts.checks.get(part.id);
  const current = check?.version === version;
  const warnings = current ? (check?.warnings ?? 0) : 0;
  const failed = mesh?.state === 'failed';
  const bodiless = mesh?.state === 'ready' && mesh.bodies.length === 0;
  const status = printed
    ? 'printed'
    : failed || bodiless
      ? 'planned'
      : current && warnings === 0
        ? 'checked'
        : 'modeled';
  return { status, warnings, failed, outdated: !printed && prints.size > 0 };
}
