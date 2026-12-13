import {
  AGENT_ALIASES,
  AGENT_PREFIXES,
  type GeneratedKnownAgent,
  KNOWN_AGENTS,
} from "./generated-rules.js";
import { trimWhitespace } from "./whitespace.js";

export type KnownAgent = GeneratedKnownAgent;

export type AgentName = KnownAgent | (string & {});

const KNOWN_AGENT_NAMES: ReadonlySet<string> = new Set(KNOWN_AGENTS);

// Known names and aliases match case-insensitively. Only ASCII letters are
// folded so every implementation agrees (see SPEC.md). Custom names keep
// their original case.
export function normalizeAgentName(value: string | undefined): AgentName | null {
  const normalized = value == null ? null : trimWhitespace(value);

  if (normalized == null || normalized === "") {
    return null;
  }

  const lower = asciiLowercase(normalized);
  const alias = Object.hasOwn(AGENT_ALIASES, lower)
    ? AGENT_ALIASES[lower as keyof typeof AGENT_ALIASES]
    : undefined;

  if (alias != null) {
    return alias;
  }

  const prefixed = AGENT_PREFIXES.find(([prefix]) => lower.startsWith(prefix));

  if (prefixed != null) {
    return prefixed[1];
  }

  if (KNOWN_AGENT_NAMES.has(lower)) {
    return lower;
  }

  return normalized;
}

function asciiLowercase(value: string): string {
  return value.replace(/[A-Z]/g, (character) => character.toLowerCase());
}
