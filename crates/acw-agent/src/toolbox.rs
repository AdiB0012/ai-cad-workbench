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
        for phase in [Phase::Clarify, Phase::Plan, Phase::Act] {
            assert!(!names(phase).contains(&"start_print".to_string()));
        }
    }

    #[test]
    fn each_tool_comes_with_its_summary_and_a_schema_of_its_own() {
        for tool in offered(Phase::Clarify) {
            assert!(!tool.description.is_empty(), "{}", tool.name);
            assert_eq!(tool.input_schema["type"], "object", "{}", tool.name);
            assert!(!tool.input_schema.to_string().contains("$ref"));
            // Provider rules for a tool's name (Anthropic and OpenAI alike).
            assert!(
                tool.name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                    && (1..=64).contains(&tool.name.len()),
                "{}",
                tool.name
            );
        }
    }
}
