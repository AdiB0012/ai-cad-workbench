//! The tool list each phase offers the model (docs/architecture.md, "Agent
//! phases"): the tool list enforces the phases. Clarify and Plan offer only
//! `read` tools, and Plan none to ask the user again; Act adds the rest; no
//! model sees a `never_ai` tool.

use std::sync::LazyLock;

use acw_gateway::ToolDef;
use acw_tools::{Context, Phase, Registry, catalogue};
use serde_json::json;

/// The tool lists of this build, made once from the registry.
struct Toolbox {
    clarify: Vec<ToolDef>,
    plan: Vec<ToolDef>,
    act: Vec<ToolDef>,
}

static TOOLBOX: LazyLock<Toolbox> = LazyLock::new(|| {
    let registry = Registry::new();
    let catalogue = catalogue::generate(&registry);
    let offered = |phase: Phase| -> Vec<ToolDef> {
        registry
            .offered(&Context::agent(phase))
            .into_iter()
            .map(|spec| ToolDef {
                // Providers take names without the version; a call by name
                // runs the tool's latest version, the one offered here.
                name: spec.name.to_string(),
                description: spec.summary.to_string(),
                input_schema: catalogue::inlined_input(&catalogue, &spec.id())
                    .unwrap_or_else(|| json!({ "type": "object" })),
            })
            .collect()
    };
    Toolbox {
        clarify: offered(Phase::Clarify),
        plan: offered(Phase::Plan),
        act: offered(Phase::Act),
    }
});

/// The tools a request in `phase` offers, in name order, so the list is the
/// same for every request of the phase (architecture, "Context builder").
pub fn offered(phase: Phase) -> Vec<ToolDef> {
    let toolbox = &*TOOLBOX;
    match phase {
        Phase::Clarify => toolbox.clarify.clone(),
        Phase::Plan => toolbox.plan.clone(),
        Phase::Act => toolbox.act.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(phase: Phase) -> Vec<String> {
        offered(phase).into_iter().map(|t| t.name).collect()
    }

    #[test]
    fn clarify_and_plan_offer_only_read_tools() {
        let registry = Registry::new();
        for phase in [Phase::Clarify, Phase::Plan] {
            let names = names(phase);
            assert!(names.contains(&"submit_plan".to_string()), "{names:?}");
            assert!(names.contains(&"get_model_summary".to_string()));
            for name in &names {
                let spec = registry.find(name).unwrap().spec;
                assert_eq!(spec.effect, acw_tools::spec::Effect::Read, "{name}");
            }
        }
        // F-203: Clarify asks; Plan follows the answers and asks no more.
        let mut plan = names(Phase::Plan);
        plan.push("ask_questions".to_string());
        plan.sort();
        let mut clarify = names(Phase::Clarify);
        clarify.sort();
        assert_eq!(clarify, plan);
    }

    #[test]
    fn act_adds_the_propose_tools_and_no_model_sees_start_print() {
        let act = names(Phase::Act);
        assert!(act.contains(&"set_parameter".to_string()), "{act:?}");
        assert!(act.len() > names(Phase::Plan).len());
        // Claude on the user's plan gets the same lists over the app's MCP
        // server (AD-23).
        let registry = Registry::new();
        for phase in [Phase::Clarify, Phase::Plan, Phase::Act] {
            assert!(!names(phase).contains(&"start_print".to_string()));
            for name in names(phase) {
                let spec = registry.find(&name).unwrap().spec;
                assert_ne!(spec.risk, acw_tools::spec::Risk::NeverAi, "{name}");
            }
        }
    }

    /// The Anthropic API refuses a request whose tool has `allOf`, `anyOf`
    /// or `oneOf` at the top of its input schema. `add_hole` and
    /// `add_pattern` have one, so every phase's tools are checked in the
    /// form the adapter sends.
    #[test]
    fn every_tool_goes_to_anthropic_in_a_form_it_takes() {
        let mut moved = Vec::new();
        for phase in [Phase::Clarify, Phase::Plan, Phase::Act] {
            for tool in offered(phase) {
                let sent = acw_gateway::anthropic::tool_json(&tool);
                let schema = &sent["input_schema"];
                assert_eq!(schema["type"], "object", "{}", tool.name);
                for keyword in ["allOf", "anyOf", "oneOf"] {
                    assert!(
                        schema.get(keyword).is_none(),
                        "{} keeps {keyword}",
                        tool.name
                    );
                    if tool.input_schema.get(keyword).is_some() {
                        moved.push(tool.name.clone());
                        assert!(sent["description"].as_str().unwrap().contains(keyword));
                    }
                }
            }
        }
        // The two tools the owner's run on 2026-12-19 tripped over.
        assert!(moved.contains(&"add_hole".to_string()), "{moved:?}");
        assert!(moved.contains(&"add_pattern".to_string()), "{moved:?}");
    }

    #[test]
    fn each_tool_comes_with_its_summary_and_a_schema_of_its_own() {
        for tool in offered(Phase::Clarify) {
            assert!(!tool.description.is_empty(), "{}", tool.name);
            assert_eq!(tool.input_schema["type"], "object", "{}", tool.name);
            assert!(!tool.input_schema.to_string().contains("$ref"));
            // Provider rules for a tool's name (Anthropic and OpenAI alike).
            // Claude Code puts `mcp__acw__` before it.
            assert!(
                tool.name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                    && (1..=64 - "mcp__acw__".len()).contains(&tool.name.len()),
                "{}",
                tool.name
            );
        }
    }
}
