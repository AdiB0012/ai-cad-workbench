import type { CapabilitiesView, CapabilityName, CapabilityOrigin, ChatAbilities, Failure, ModelProvider } from './types';

/** Capability values by name, as detection finds them or the user sets them (F-302). */
export type CapabilityValues = Partial<Record<CapabilityName, boolean | number>>;

/** What the mocked detection finds for a model, and who it asked. */
export interface MockDetection {
  found: CapabilityValues;
  source: CapabilitiesView['source'];
}

/** The capabilities, in the order the core lists them. */
export const CAPABILITY_NAMES: CapabilityName[] = [
  'tools',
  'images',
  'structured_output',
  'streaming',
  'thinking',
  'context_tokens',
  'output_tokens',
];

/** What each adapter decides itself, as the core's adapters do: Claude on the plan calls no tools (AD-22). */
const FIXED: Record<ModelProvider, CapabilityValues> = {
  anthropic: { streaming: true },
  claude_code: { tools: false, structured_output: false, streaming: true },
  openai_compatible: {},
};

/** What the core assumes where nobody said: what it did before detection. */
const ASSUMED: Record<CapabilityName, boolean | number | null> = {
  tools: true,
  images: true,
  structured_output: false,
  streaming: true,
  thinking: false,
  context_tokens: null,
  output_tokens: null,
};

/** Whether `provider`'s adapter decides the capability `name` itself. */
export function fixedFor(provider: ModelProvider, name: CapabilityName): boolean {
  return name in FIXED[provider];
}

/**
 * The capabilities of `provider`'s `model`, as the core's models slice has
 * them: fixed, over set by hand, over detected, over assumed. `null` while
 * no model is named.
 */
export function mockCapabilities(
  provider: ModelProvider,
  model: string,
  set: CapabilityValues,
  answer: MockDetection | Failure | undefined,
): CapabilitiesView | null {
  if (model === '') return null;
  const failed = answer !== undefined && 'code' in answer;
  const detection = answer !== undefined && !('code' in answer) ? answer : null;
  const found = detection?.found ?? {};
  const fixed = FIXED[provider];
  const values = CAPABILITY_NAMES.map((name) => {
    const [value, origin]: [boolean | number | null, CapabilityOrigin] =
      fixed[name] !== undefined
        ? [fixed[name], 'fixed']
        : set[name] !== undefined
          ? [set[name], 'set']
          : found[name] !== undefined
            ? [found[name], 'detected']
            : [ASSUMED[name], 'assumed'];
    return { name, value, origin, detected: found[name] ?? null };
  });
  return {
    model,
    values,
    detected: detection !== null,
    source: detection?.source ?? null,
    error: failed ? answer : null,
  };
}

/** What the chat panel needs of `view`; what the core assumes without one. */
export function mockAbilities(view: CapabilitiesView | null): ChatAbilities {
  const value = (name: CapabilityName) => view?.values.find((v) => v.name === name)?.value ?? ASSUMED[name];
  return { images: value('images') === true, tools: value('tools') === true, thinking: value('thinking') === true };
}
