# agenthint Detection Spec

This document defines the early detection contract for agent-aware tools.

## Result

An implementation should expose this shape:

```ts
type AgentHintResult = {
  isAgent: boolean
  agent: string | null
  confidence: number
  signals: string[]
}
```

`confidence` is a number from `0` to `1`.

## Signal Classes

Implementations may use multiple signal classes:

- environment variables
- parent process names
- terminal metadata
- stdio TTY state
- explicit user overrides

## Explicit Agent Convention

Tools and agents should prefer `AI_AGENT` when they can set an explicit runtime hint:

```sh
AI_AGENT=codex my-tool
AI_AGENT=claude-code_2-1-316_agent my-tool
AI_AGENT=my-custom-agent my-tool
```

`AI_AGENT` should be checked before heuristic signals. Leading and trailing whitespace is trimmed, and empty or whitespace-only values should be ignored.

Heuristic environment values that are empty or whitespace-only should also be ignored.

For portability, whitespace means exactly the ASCII characters space, tab (`\t`), line feed (`\n`), vertical tab (`\v`), form feed (`\f`), and carriage return (`\r`). Implementations should not rely on their language's native trim, which differs on non-ASCII characters such as U+00A0, U+0085, and U+FEFF; those characters are treated as ordinary values. The same rule applies to `AGENTHINT_AGENT`, parent process names, and `agenthint init <name>`.

### Agent Name Normalization

Known agent names and their aliases match case-insensitively and normalize to the lowercase canonical name. Only the ASCII letters `A`-`Z` are folded, so implementations agree regardless of their native lowercase rules. Other values, including custom agent names, keep their original case.

| Value | Normalized agent |
| --- | --- |
| a known agent name, such as `Codex` | the lowercase name, such as `codex` |
| `github-copilot`, `github-copilot-cli` | `copilot` |
| `claude-code/<anything>`, `claude-code_<anything>` | `claude-code` |
| `github_copilot_<anything>` | `copilot` |
| `roo` | `roo-code` |
| `kilo-code`, `kilo` | `kilocode` |
| `vibe` | `mistral-vibe` |

Some agents set `AI_AGENT` themselves with a version or surface after the name. Claude Code sends `claude-code_<version>_<surface>`, for example `claude-code_2-1-316_agent`, and GitHub Copilot in VS Code sends `github_copilot_vscode_agent`. The version and surface are not part of the result: Claude Code's `agent` (model tool calls) and `harness` (hooks, status line) surfaces both normalize to `claude-code`.

The same normalization applies to `AGENTHINT_AGENT` and `agenthint init <name>`. After the ASCII trim, `init` rejects empty names and names that start with `-`. It writes usage to stderr and exits with code 2.

## Override Conventions

`AGENTHINT_DISABLE` forces a no-agent result and `AGENTHINT_FORCE` forces an agent result; both take precedence over `AI_AGENT` and heuristics. When `AGENTHINT_FORCE` is set, `AGENTHINT_AGENT` optionally names the forced agent; otherwise the agent is `unknown`. Truthy values are `1`, `true`, `yes`, and `on`, case-insensitively.

## Signal Ordering and Ties

To keep results portable across implementations:

- Heuristic matches report every matching signal, deduplicated, in rule-registry order.
- When multiple heuristic rules match with equal confidence, the earliest rule in the registry wins.

## Parent Process Signals

Implementations may inspect the direct parent process name as a low-confidence heuristic. Parent process checks should be configurable because process names can be unavailable, ambiguous, platform-specific, or controlled by wrappers.

Parent process diagnostics should report only a normalized executable name, for example `process:parent:codex`, not a full path.

## Known Environment Signals

Initial candidates:

- `AI_AGENT`
- `CODEX_SANDBOX`
- `CODEX_CI`
- `CODEX_THREAD_ID`
- `CODEX_SANDBOX_NETWORK_DISABLED`
- `KILO`
- `KILO_PID`
- `CLAUDE_CODE_CHILD_SESSION`
- `CURSOR_AGENT`
- `GEMINI_CLI`
- `AUGMENT_AGENT`
- `AMP_CURRENT_THREAD_ID`
- `OPENCODE`
- `OPENCODE_PID`
- `COPILOT_CLI`
- `COPILOT_AGENT`
- `REPL_ID`
- `ANTIGRAVITY_AGENT`
- `PI_CODING_AGENT`
- `WINDSURF_CASCADE_TERMINAL`
- `CLINE_ACTIVE`
- `ROO_ACTIVE`
- `AGENTHINT_FORCE`
- `AGENTHINT_AGENT`
- `AGENTHINT_DISABLE`

Heuristic signals should be variables that an agent runtime sets for its own tool calls. Variables that people set in a shell profile (for example `CODEX_HOME`, `COPILOT_GITHUB_TOKEN`, or `AIDER_*` configuration) or that an IDE sets for every integrated terminal (for example `CURSOR_TRACE_ID`, or `CLAUDECODE`, which Claude Code IDE extensions set in their integrated terminals) must not be treated as agent signals.

A variable that the agent sets with a different value for human-driven commands, such as `OPENCLAW_SHELL`, needs a value check. The rule registry matches names only, so such variables are not used yet.

Implementations must not print environment variable values by default. Signal names are enough for diagnostics.

`CLAUDE_CODE_IS_COWORK` is a classifier only. It may select `cowork` when another Claude signal is present, including an `AI_AGENT` value that normalizes to `claude-code`, but should not be treated as an agent signal by itself. When it does select `cowork`, `env:CLAUDE_CODE_IS_COWORK` is included in `signals` to keep the classification explainable.

Stdio TTY hints such as `stdio:stdout-not-tty` are opt-in library signals only. They require an explicit `stdoutIsTTY: false` or `stdinIsTTY: false` option and must not mark the process as an agent. CLI defaults must not auto-report piped output as an agent signal.

Known agent names without stable heuristic signals should still be supported through `AI_AGENT`.
Current explicit-only known names:

- `kiro-cli`
- `mistral-vibe`
- `openclaw`
- `v0`

## Known Filesystem Signals

- `/opt/.devin`

Filesystem checks should be documented and configurable.

## Output Safety

Human-readable output should replace Unicode control characters (general category Cc) from dynamic values such as agent names and signal names with U+FFFD. This keeps env-derived values from injecting terminal escape sequences. JSON output should rely on standard JSON escaping instead.

## Exit Codes

The `agenthint` CLI should use:

- `0`: agent runtime likely detected
- `1`: agent runtime not detected
- `2`: invalid usage or detection error

Subcommands that only print setup information, such as `agenthint init <agent>`, should exit `0` when invoked successfully.

`agenthint --version` should print `agenthint <version>` and exit `0`.

`agenthint --json` should return the raw detection result. `agenthint doctor --json` may return a richer diagnostic object that includes setup advice while preserving the same detection-based exit code as `agenthint doctor`.

The `setup.kind` field in `doctor --json` identifies the source of the advice. Its values follow detection priority.

| Kind | Source |
| --- | --- |
| `disabled` | `AGENTHINT_DISABLE` overrides all other signals |
| `forced` | `AGENTHINT_FORCE` overrides normal detection |
| `explicit` | `AI_AGENT` identifies the agent |
| `heuristic` | Environment, filesystem or parent process signals identify the agent |
| `missing` | No agent signal matched |

The `disabled` and `forced` results explain the override in `setup.message` and omit `setup.hint`.

## Security

Agent detection must not be used as an authorization, sandboxing, policy, or trust boundary. Treat all results as hints for user experience only.
