use std::collections::HashMap;
use std::fmt::Write;
use std::path::Path;
use std::process::Command;

mod generated_messages;
mod generated_rules;

#[derive(Debug, Clone, PartialEq)]
pub struct AgentHintResult {
    pub is_agent: bool,
    pub agent: Option<String>,
    pub confidence: f32,
    pub signals: Vec<String>,
}

impl AgentHintResult {
    pub fn no_agent() -> Self {
        Self {
            is_agent: false,
            agent: None,
            confidence: 0.0,
            signals: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DetectAgentOptions {
    pub env: HashMap<String, String>,
    pub stdin_is_tty: Option<bool>,
    pub stdout_is_tty: Option<bool>,
    pub check_filesystem: bool,
    pub check_parent_process: bool,
    pub parent_process_name: Option<String>,
}

impl Default for DetectAgentOptions {
    fn default() -> Self {
        Self {
            // vars_os with lossy conversion avoids panicking on invalid Unicode
            // and matches the U+FFFD replacement used by the Node implementation.
            env: std::env::vars_os()
                .map(|(key, value)| {
                    (
                        key.to_string_lossy().into_owned(),
                        value.to_string_lossy().into_owned(),
                    )
                })
                .collect(),
            stdin_is_tty: None,
            stdout_is_tty: None,
            check_filesystem: true,
            check_parent_process: true,
            parent_process_name: None,
        }
    }
}

/// Trims the ASCII whitespace set defined in SPEC.md (space, tab, LF, VT, FF, CR).
///
/// Native trim functions disagree on non-ASCII whitespace, so every implementation
/// trims this exact set instead.
pub fn trim_whitespace(value: &str) -> &str {
    value.trim_matches([' ', '\t', '\n', '\x0B', '\x0C', '\r'])
}

/// Replaces Unicode control characters (general category Cc) so env-derived
/// values cannot inject terminal escape sequences into human-readable output.
pub fn sanitize_for_display(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_control() {
                '\u{FFFD}'
            } else {
                character
            }
        })
        .collect()
}

/// The shared help text used by the CLI.
pub fn format_help() -> &'static str {
    generated_messages::HELP
}

pub fn detect_agent() -> AgentHintResult {
    detect_agent_with_options(DetectAgentOptions::default())
}

pub fn detect_agent_with_options(options: DetectAgentOptions) -> AgentHintResult {
    if is_truthy(options.env.get("AGENTHINT_DISABLE")) {
        return AgentHintResult {
            is_agent: false,
            agent: None,
            confidence: 1.0,
            signals: vec!["env:AGENTHINT_DISABLE".to_string()],
        };
    }

    if is_truthy(options.env.get("AGENTHINT_FORCE")) {
        return AgentHintResult {
            is_agent: true,
            agent: Some(
                normalize_agent_name(options.env.get("AGENTHINT_AGENT"))
                    .unwrap_or_else(|| "unknown".to_string()),
            ),
            confidence: 1.0,
            signals: vec!["env:AGENTHINT_FORCE".to_string()],
        };
    }

    if let Some(result) = from_ai_agent_env_var(&options.env) {
        return result;
    }

    let matches = detection_matches(&options.env);
    if let Some(best) = matches.iter().reduce(|best, current| {
        if current.confidence > best.confidence {
            current
        } else {
            best
        }
    }) {
        let mut signals: Vec<String> = Vec::new();
        for signal in matches.iter().flat_map(|agent_match| &agent_match.signals) {
            if !signals.contains(signal) {
                signals.push(signal.clone());
            }
        }

        return AgentHintResult {
            is_agent: true,
            agent: Some(best.agent.clone()),
            confidence: best.confidence,
            signals,
        };
    }

    if options.check_filesystem && Path::new("/opt/.devin").exists() {
        return AgentHintResult {
            is_agent: true,
            agent: Some("devin".to_string()),
            confidence: 0.9,
            signals: vec!["file:/opt/.devin".to_string()],
        };
    }

    if let Some(result) = from_parent_process(&options) {
        return result;
    }

    let tty_signals = tty_hints(&options);
    if !tty_signals.is_empty() {
        return AgentHintResult {
            is_agent: false,
            agent: None,
            confidence: 0.2,
            signals: tty_signals,
        };
    }

    AgentHintResult::no_agent()
}

pub fn format_explanation(result: &AgentHintResult) -> String {
    let status = if result.is_agent {
        generated_messages::EXPLAIN_DETECTED
    } else {
        generated_messages::EXPLAIN_NOT_DETECTED
    };
    let agent = result
        .agent
        .as_ref()
        .map(|agent| format!("\nagent: {}", sanitize_for_display(agent)))
        .unwrap_or_default();
    let signals = if result.signals.is_empty() {
        "\nsignals: none".to_string()
    } else {
        format!(
            "\nsignals: {}",
            result
                .signals
                .iter()
                .map(|signal| sanitize_for_display(signal))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };

    format!(
        "{status}{agent}\nconfidence: {:.2}{signals}",
        result.confidence
    )
}

fn doctor_override(result: &AgentHintResult) -> Option<(&'static str, &'static str)> {
    if result.signals.iter().any(|s| s == "env:AGENTHINT_DISABLE") {
        Some(("disabled", generated_messages::DOCTOR_DISABLED_MESSAGE))
    } else if result.signals.iter().any(|s| s == "env:AGENTHINT_FORCE") {
        Some(("forced", generated_messages::DOCTOR_FORCED_MESSAGE))
    } else {
        None
    }
}

pub fn format_doctor(result: &AgentHintResult) -> String {
    let status = if result.is_agent {
        generated_messages::DOCTOR_DETECTED
    } else {
        generated_messages::DOCTOR_NOT_DETECTED
    };
    let agent = result
        .agent
        .as_deref()
        .map(sanitize_for_display)
        .unwrap_or_else(|| "none".to_string());
    let signals = if result.signals.is_empty() {
        "none".to_string()
    } else {
        result
            .signals
            .iter()
            .map(|signal| sanitize_for_display(signal))
            .collect::<Vec<_>>()
            .join(", ")
    };

    let setup = if let Some((_, message)) = doctor_override(result) {
        format!("setup: {message}")
    } else if result.signals.iter().any(|signal| signal == "env:AI_AGENT") {
        generated_messages::DOCTOR_EXPLICIT_TEXT.to_string()
    } else if result.is_agent {
        format!(
            "{}\nhint: {}",
            generated_messages::DOCTOR_HEURISTIC_TEXT,
            sanitize_for_display(&setup_hint(result.agent.as_deref().unwrap_or("unknown")))
        )
    } else {
        format!(
            "{}\n{}",
            generated_messages::DOCTOR_MISSING_TEXT,
            generated_messages::DOCTOR_MISSING_HINT_TEXT
        )
    };

    format!(
        "agenthint doctor\n\nstatus: {status}\nagent: {agent}\nconfidence: {:.2}\nsignals: {signals}\n\n{setup}\n\n{}",
        result.confidence,
        generated_messages::DOCTOR_SECURITY_TEXT
    )
}

pub fn format_doctor_json(result: &AgentHintResult) -> String {
    let status = if result.is_agent {
        generated_messages::DOCTOR_DETECTED
    } else {
        generated_messages::DOCTOR_NOT_DETECTED
    };
    let agent = result
        .agent
        .as_ref()
        .map(|agent| format!("\"{}\"", escape_json(agent)))
        .unwrap_or_else(|| "null".to_string());
    let signals = result
        .signals
        .iter()
        .map(|signal| format!("\"{}\"", escape_json(signal)))
        .collect::<Vec<_>>()
        .join(",\n    ");
    let setup = doctor_setup_json(result);

    format!(
        "{{\n  \"status\": \"{status}\",\n  \"agent\": {agent},\n  \"confidence\": {},\n  \"signals\": [{}],\n  \"setup\": {setup},\n  \"security\": \"{}\"\n}}",
        format_confidence(result.confidence),
        if signals.is_empty() {
            String::new()
        } else {
            format!("\n    {signals}\n  ")
        },
        escape_json(generated_messages::DOCTOR_SECURITY_JSON)
    )
}

fn doctor_setup_json(result: &AgentHintResult) -> String {
    if let Some((kind, message)) = doctor_override(result) {
        return format!(
            "{{\n    \"kind\": \"{kind}\",\n    \"message\": \"{}\"\n  }}",
            escape_json(message)
        );
    }

    if result.signals.iter().any(|signal| signal == "env:AI_AGENT") {
        return format!(
            "{{\n    \"kind\": \"explicit\",\n    \"message\": \"{}\"\n  }}",
            escape_json(generated_messages::DOCTOR_EXPLICIT_MESSAGE)
        );
    }

    if result.is_agent {
        let agent = result.agent.as_deref().unwrap_or("unknown");
        return format!(
            "{{\n    \"kind\": \"heuristic\",\n    \"message\": \"{}\",\n    \"hint\": \"{}\"\n  }}",
            escape_json(generated_messages::DOCTOR_HEURISTIC_MESSAGE),
            escape_json(&setup_hint(agent))
        );
    }

    format!(
        "{{\n    \"kind\": \"missing\",\n    \"message\": \"{}\",\n    \"hint\": \"{}\"\n  }}",
        escape_json(generated_messages::DOCTOR_MISSING_MESSAGE),
        escape_json(generated_messages::DOCTOR_MISSING_HINT)
    )
}

pub fn format_init(agent: Option<&str>) -> String {
    let Some(agent) = normalize_agent_name(agent.map(|value| value.to_string()).as_ref())
        .filter(|agent| !agent.starts_with('-'))
    else {
        return generated_messages::INIT_USAGE.to_string();
    };

    generated_messages::INIT_OUTPUT.replace("{agent}", &sanitize_for_display(&agent))
}

pub fn to_json(result: &AgentHintResult) -> String {
    let agent = result
        .agent
        .as_ref()
        .map(|agent| format!("\"{}\"", escape_json(agent)))
        .unwrap_or_else(|| "null".to_string());
    let signals = result
        .signals
        .iter()
        .map(|signal| format!("\"{}\"", escape_json(signal)))
        .collect::<Vec<_>>()
        .join(",\n    ");

    format!(
        "{{\n  \"isAgent\": {},\n  \"agent\": {},\n  \"confidence\": {},\n  \"signals\": [{}]\n}}",
        result.is_agent,
        agent,
        format_confidence(result.confidence),
        if signals.is_empty() {
            String::new()
        } else {
            format!("\n    {signals}\n  ")
        }
    )
}

#[derive(Debug, Clone)]
struct AgentMatch {
    agent: String,
    confidence: f32,
    signals: Vec<String>,
}

fn from_ai_agent_env_var(env: &HashMap<String, String>) -> Option<AgentHintResult> {
    let agent = normalize_agent_name(env.get("AI_AGENT"))?;
    let mut signals = vec!["env:AI_AGENT".to_string()];

    // Claude Code sets AI_AGENT natively, so Cowork must be classified here too.
    let agent = if agent == "claude-code" {
        let cowork = present(env, &["CLAUDE_CODE_IS_COWORK"]);
        let is_cowork = !cowork.is_empty();
        signals.extend(cowork);
        if is_cowork {
            "cowork".to_string()
        } else {
            agent
        }
    } else {
        agent
    };

    Some(AgentHintResult {
        is_agent: true,
        agent: Some(agent),
        confidence: 0.98,
        signals,
    })
}

fn detection_matches(env: &HashMap<String, String>) -> Vec<AgentMatch> {
    let mut matches = Vec::new();

    for rule in generated_rules::ENVIRONMENT_RULES {
        let mut signals = present(env, rule.names);
        if signals.is_empty() {
            continue;
        }

        let mut agent = rule.agent;
        if rule.agent == "claude-code" {
            let cowork_signals = present(env, &["CLAUDE_CODE_IS_COWORK"]);
            if !cowork_signals.is_empty() {
                agent = "cowork";
                signals.extend(cowork_signals);
            }
        }

        matches.push(AgentMatch {
            agent: agent.to_string(),
            confidence: rule.confidence,
            signals,
        });
    }

    matches
}

fn from_parent_process(options: &DetectAgentOptions) -> Option<AgentHintResult> {
    if !options.check_parent_process {
        return None;
    }

    let raw_name = options
        .parent_process_name
        .clone()
        .or_else(parent_process_name)?;
    let name = normalize_process_name(&raw_name)?;
    let agent = agent_from_process_name(&name)?;

    Some(AgentHintResult {
        is_agent: true,
        agent: Some(agent.to_string()),
        confidence: 0.55,
        signals: vec![format!("process:parent:{name}")],
    })
}

fn parent_process_name() -> Option<String> {
    let ppid = parent_pid()?;

    if ppid == 0 {
        return None;
    }

    let ppid = ppid.to_string();
    let proc_path = format!("/proc/{ppid}/comm");

    if let Ok(value) = std::fs::read_to_string(proc_path) {
        let trimmed = trim_whitespace(&value);
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }

    let output = Command::new("ps")
        .args(["-o", "comm=", "-p", ppid.as_str()])
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let value = String::from_utf8(output.stdout).ok()?;
    let trimmed = trim_whitespace(&value);

    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[cfg(unix)]
fn parent_pid() -> Option<u32> {
    Some(std::os::unix::process::parent_id())
}

#[cfg(not(unix))]
fn parent_pid() -> Option<u32> {
    None
}

fn normalize_process_name(value: &str) -> Option<String> {
    let trimmed = trim_whitespace(value);
    if trimmed.is_empty() {
        return None;
    }

    let file_name = Path::new(trimmed).file_name()?.to_string_lossy();
    let lower = file_name.to_lowercase();

    Some(lower.strip_suffix(".exe").unwrap_or(&lower).to_string())
}

fn agent_from_process_name(name: &str) -> Option<&'static str> {
    generated_rules::PARENT_PROCESS_RULES
        .iter()
        .find(|rule| rule.names.contains(&name))
        .map(|rule| rule.agent)
}

fn present(env: &HashMap<String, String>, names: &[&str]) -> Vec<String> {
    names
        .iter()
        .filter(|name| env.get(**name).is_some_and(|value| has_value(value)))
        .map(|name| format!("env:{name}"))
        .collect()
}

fn has_value(value: &str) -> bool {
    !trim_whitespace(value).is_empty()
}

fn tty_hints(options: &DetectAgentOptions) -> Vec<String> {
    let mut signals = Vec::new();

    if options.stdout_is_tty == Some(false) {
        signals.push("stdio:stdout-not-tty".to_string());
    }

    if options.stdin_is_tty == Some(false) {
        signals.push("stdio:stdin-not-tty".to_string());
    }

    signals
}

fn is_truthy(value: Option<&String>) -> bool {
    value.is_some_and(|value| matches!(value.to_lowercase().as_str(), "1" | "true" | "yes" | "on"))
}

fn normalize_agent_name(value: Option<&String>) -> Option<String> {
    let normalized = trim_whitespace(value?);
    if normalized.is_empty() {
        return None;
    }

    // Known names and aliases match case-insensitively. Only ASCII letters are
    // folded so every implementation agrees (see SPEC.md). Custom names keep
    // their original case.
    let lower = normalized.to_ascii_lowercase();
    if let Some((_, agent)) = generated_rules::AGENT_ALIASES
        .iter()
        .find(|(alias, _)| lower == *alias)
        .or_else(|| {
            generated_rules::AGENT_PREFIXES
                .iter()
                .find(|(prefix, _)| lower.starts_with(prefix))
        })
    {
        return Some((*agent).to_string());
    }

    let agent = if generated_rules::KNOWN_AGENTS.contains(&lower.as_str()) {
        lower.as_str()
    } else {
        normalized
    };
    Some(agent.to_string())
}

fn setup_hint(agent: &str) -> String {
    if let Some((_, hint)) = generated_messages::AGENT_HINTS
        .iter()
        .find(|(name, _)| *name == agent)
    {
        return (*hint).to_string();
    }

    generated_messages::DOCTOR_FALLBACK_HINT.replace("{agent}", agent)
}

fn escape_json(value: &str) -> String {
    let mut escaped = String::new();

    for character in value.chars() {
        match character {
            '"' => escaped.push_str("\\\""),
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            '\u{08}' => escaped.push_str("\\b"),
            '\u{0c}' => escaped.push_str("\\f"),
            character if character <= '\u{1f}' => {
                write!(&mut escaped, "\\u{:04x}", character as u32).unwrap();
            }
            _ => escaped.push(character),
        }
    }

    escaped
}

fn format_confidence(confidence: f32) -> String {
    if confidence == 0.0 {
        "0".to_string()
    } else if confidence == 1.0 {
        "1".to_string()
    } else {
        confidence.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn env(entries: &[(&str, &str)]) -> HashMap<String, String> {
        entries
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    fn detect(env: HashMap<String, String>) -> AgentHintResult {
        detect_agent_with_options(DetectAgentOptions {
            env,
            check_filesystem: false,
            check_parent_process: false,
            ..DetectAgentOptions::default()
        })
    }

    #[test]
    fn matches_shared_detection_fixtures() {
        let fixture_path = format!(
            "{}/../../fixtures/detection-cases.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let fixtures: Value =
            serde_json::from_str(&std::fs::read_to_string(fixture_path).unwrap()).unwrap();
        let fixtures = fixtures.as_array().unwrap();

        for fixture in fixtures {
            let name = fixture["name"].as_str().unwrap();
            let fixture_env = fixture["env"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(key, value)| (key.to_string(), value.as_str().unwrap().to_string()))
                .collect::<HashMap<_, _>>();
            let parent_process_name = fixture["parentProcessName"].as_str().map(str::to_string);
            let result = detect_agent_with_options(DetectAgentOptions {
                env: fixture_env,
                check_filesystem: false,
                check_parent_process: parent_process_name.is_some(),
                parent_process_name,
                ..DetectAgentOptions::default()
            });
            let expected_agent = fixture["agent"].as_str();
            let expected_signals = fixture["signals"]
                .as_array()
                .unwrap()
                .iter()
                .map(|signal| signal.as_str().unwrap().to_string())
                .collect::<Vec<_>>();

            assert_eq!(
                result.is_agent,
                fixture["isAgent"].as_bool().unwrap(),
                "{name}"
            );
            assert_eq!(result.agent.as_deref(), expected_agent, "{name}");
            assert_eq!(
                result.confidence,
                fixture["confidence"].as_f64().unwrap() as f32,
                "{name}"
            );
            assert_eq!(result.signals, expected_signals, "{name}");
        }
    }

    #[test]
    fn matches_shared_cli_fixtures() {
        let fixture_path = format!(
            "{}/../../fixtures/cli-cases.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let fixtures: Value =
            serde_json::from_str(&std::fs::read_to_string(fixture_path).unwrap()).unwrap();
        let fixtures = fixtures.as_array().unwrap();

        for fixture in fixtures {
            let name = fixture["name"].as_str().unwrap();
            let args = fixture["args"]
                .as_array()
                .unwrap()
                .iter()
                .map(|arg| arg.as_str().unwrap())
                .collect::<Vec<_>>();

            // The --help and --version outputs live in the binary; tests/cli.rs covers them.
            if args.contains(&"--help") || args.contains(&"--version") {
                continue;
            }

            let fixture_env = fixture["env"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(key, value)| (key.to_string(), value.as_str().unwrap().to_string()))
                .collect::<HashMap<_, _>>();
            let result = detect(fixture_env);
            let output = if args.contains(&"doctor") {
                if args.contains(&"--json") {
                    format!("{}\n", format_doctor_json(&result))
                } else {
                    format!("{}\n", format_doctor(&result))
                }
            } else if args.contains(&"--json") {
                format!("{}\n", to_json(&result))
            } else if args.contains(&"--explain") {
                format!("{}\n", format_explanation(&result))
            } else if let Some(init_index) = args.iter().position(|arg| *arg == "init") {
                format!("{}\n", format_init(args.get(init_index + 1).copied()))
            } else {
                String::new()
            };

            if let Some(expected) = fixture["stdout"].as_str() {
                assert_eq!(output, expected, "{name}");
            }

            if let Some(expected_values) = fixture["stdoutContains"].as_array() {
                for expected in expected_values {
                    assert!(output.contains(expected.as_str().unwrap()), "{name}");
                }
            }
        }
    }

    #[test]
    fn prioritizes_ai_agent() {
        let result = detect(env(&[("AI_AGENT", "custom-agent"), ("CURSOR_AGENT", "1")]));

        assert!(result.is_agent);
        assert_eq!(result.agent.as_deref(), Some("custom-agent"));
        assert_eq!(result.confidence, 0.98);
        assert_eq!(result.signals, vec!["env:AI_AGENT"]);
    }

    #[test]
    fn normalizes_known_aliases() {
        assert_eq!(
            detect(env(&[("AI_AGENT", "github-copilot-cli")]))
                .agent
                .as_deref(),
            Some("copilot")
        );
        assert_eq!(
            detect(env(&[("AI_AGENT", "claude-code/2.1.123/agent")]))
                .agent
                .as_deref(),
            Some("claude-code")
        );
        assert_eq!(
            detect(env(&[("AI_AGENT", "roo")])).agent.as_deref(),
            Some("roo-code")
        );
        assert_eq!(
            detect(env(&[("AI_AGENT", "kilo-code")])).agent.as_deref(),
            Some("kilocode")
        );
        assert_eq!(
            detect(env(&[("AI_AGENT", "vibe")])).agent.as_deref(),
            Some("mistral-vibe")
        );
    }

    #[test]
    fn matches_known_names_case_insensitively() {
        let agent = |value: &str| detect(env(&[("AI_AGENT", value)])).agent;

        assert_eq!(agent("Claude-Code").as_deref(), Some("claude-code"));
        assert_eq!(agent("CLAUDE-CODE/2.1.123").as_deref(), Some("claude-code"));
        assert_eq!(agent("GitHub-Copilot").as_deref(), Some("copilot"));
        assert_eq!(agent("Codex").as_deref(), Some("codex"));
        assert_eq!(agent("claude-codex").as_deref(), Some("claude-codex"));
        assert_eq!(agent("My-Agent").as_deref(), Some("My-Agent"));
    }

    #[test]
    fn detects_known_parent_process_names() {
        let result = detect_agent_with_options(DetectAgentOptions {
            env: HashMap::new(),
            check_filesystem: false,
            parent_process_name: Some("/usr/local/bin/codex".to_string()),
            ..DetectAgentOptions::default()
        });

        assert!(result.is_agent);
        assert_eq!(result.agent.as_deref(), Some("codex"));
        assert_eq!(result.confidence, 0.55);
        assert_eq!(result.signals, vec!["process:parent:codex"]);
    }

    #[test]
    fn can_skip_parent_process_checks() {
        let result = detect_agent_with_options(DetectAgentOptions {
            env: HashMap::new(),
            check_filesystem: false,
            check_parent_process: false,
            parent_process_name: Some("codex".to_string()),
            ..DetectAgentOptions::default()
        });

        assert!(!result.is_agent);
        assert_eq!(result.agent, None);
    }

    #[test]
    fn detects_known_environment_signals() {
        let cases = [
            ("cursor", vec![("CURSOR_AGENT", "1")]),
            ("gemini", vec![("GEMINI_CLI", "true")]),
            ("codex", vec![("CODEX_CI", "1")]),
            ("augment-cli", vec![("AUGMENT_AGENT", "true")]),
            ("amp", vec![("AMP_CURRENT_THREAD_ID", "thread")]),
            ("opencode", vec![("OPENCODE", "1")]),
            ("opencode", vec![("OPENCODE_PID", "4242")]),
            ("codex", vec![("CODEX_SANDBOX_NETWORK_DISABLED", "1")]),
            ("copilot", vec![("COPILOT_AGENT", "1")]),
            ("claude-code", vec![("CLAUDE_CODE_CHILD_SESSION", "1")]),
            ("copilot", vec![("COPILOT_CLI", "1")]),
            ("replit", vec![("REPL_ID", "id")]),
            ("antigravity", vec![("ANTIGRAVITY_AGENT", "1")]),
            ("pi", vec![("PI_CODING_AGENT", "1")]),
            ("windsurf", vec![("WINDSURF_CASCADE_TERMINAL", "1")]),
            ("cline", vec![("CLINE_ACTIVE", "true")]),
            ("roo-code", vec![("ROO_ACTIVE", "true")]),
            ("kilocode", vec![("KILO", "1")]),
            ("kilocode", vec![("KILO_PID", "4242")]),
        ];

        for (agent, entries) in cases {
            let result = detect(env(&entries));
            assert_eq!(result.agent.as_deref(), Some(agent));
        }
    }

    #[test]
    fn detects_cowork_only_with_claude() {
        let cowork = detect(env(&[
            ("CLAUDE_CODE_CHILD_SESSION", "1"),
            ("CLAUDE_CODE_IS_COWORK", "1"),
        ]));
        let not_cowork = detect(env(&[("CLAUDE_CODE_IS_COWORK", "1")]));

        assert_eq!(cowork.agent.as_deref(), Some("cowork"));
        assert_eq!(
            cowork.signals,
            vec!["env:CLAUDE_CODE_CHILD_SESSION", "env:CLAUDE_CODE_IS_COWORK"]
        );
        assert!(!not_cowork.is_agent);
    }

    #[test]
    fn equal_confidence_ties_prefer_the_earlier_rule() {
        let result = detect(env(&[("GEMINI_CLI", "1"), ("CURSOR_AGENT", "1")]));

        assert_eq!(result.agent.as_deref(), Some("cursor"));
        assert_eq!(result.signals, vec!["env:CURSOR_AGENT", "env:GEMINI_CLI"]);
    }

    #[test]
    fn supports_force_and_disable() {
        let forced = detect(env(&[
            ("AGENTHINT_FORCE", "true"),
            ("AGENTHINT_AGENT", "cursor"),
        ]));
        let disabled = detect(env(&[("AGENTHINT_DISABLE", "1"), ("CODEX_CI", "1")]));

        assert_eq!(forced.agent.as_deref(), Some("cursor"));
        assert_eq!(forced.confidence, 1.0);
        assert!(!disabled.is_agent);
        assert_eq!(disabled.confidence, 1.0);
    }

    #[test]
    fn reports_low_confidence_stdio_hints() {
        let result = detect_agent_with_options(DetectAgentOptions {
            env: HashMap::new(),
            stdout_is_tty: Some(false),
            stdin_is_tty: Some(false),
            check_filesystem: false,
            ..DetectAgentOptions::default()
        });

        assert!(!result.is_agent);
        assert_eq!(result.confidence, 0.2);
        assert_eq!(
            result.signals,
            vec!["stdio:stdout-not-tty", "stdio:stdin-not-tty"]
        );
    }

    #[test]
    fn formats_json_without_secret_values() {
        let result = detect(env(&[("COPILOT_CLI", "secret")]));
        let json = to_json(&result);

        assert!(json.contains("\"agent\": \"copilot\""));
        assert!(json.contains("env:COPILOT_CLI"));
        assert!(!json.contains("secret"));
    }

    #[test]
    fn json_escapes_control_characters() {
        let result = AgentHintResult {
            is_agent: true,
            agent: Some("custom\u{0008}\u{0000}agent".to_string()),
            confidence: 0.98,
            signals: vec!["env:AI_AGENT".to_string()],
        };
        let parsed: Value = serde_json::from_str(&to_json(&result)).unwrap();

        assert_eq!(parsed["agent"], "custom\u{0008}\u{0000}agent");
    }

    #[test]
    fn ignores_user_configuration_variables() {
        for name in [
            "CODEX_HOME",
            "COPILOT_GITHUB_TOKEN",
            "AIDER_MODEL",
            "CURSOR_TRACE_ID",
        ] {
            let result = detect(env(&[(name, "1")]));

            assert!(!result.is_agent, "{name} should not mark an agent");
            assert!(result.signals.is_empty());
        }
    }

    #[test]
    fn formats_init_advice() {
        assert!(format_init(Some("codex")).contains("AI_AGENT=codex"));
        assert!(format_init(Some("roo")).contains("AI_AGENT=roo-code"));
        assert!(format_init(None).contains("agenthint init <agent-name>"));
        assert!(format_init(Some("--help")).contains("agenthint init <agent-name>"));
    }
}
