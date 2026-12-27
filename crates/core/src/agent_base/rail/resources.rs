//! 管理 Rail 覆盖的工具和提示词，支持按任意顺序卸载并恢复之前的声明。
use super::AgentRail;
use crate::agent_base::ability::{BaseAbilityManager, ToolRegistrationState};
use crate::agent_base::prompt_builder::{PromptSection, SystemPromptBuilder};
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Default)]
struct RailResourceLayer {
    tool_cards: Vec<crate::tools::tool_card::ToolCard>,
    tool_instances: Vec<Arc<dyn crate::tools::tool_card::Tool>>,
    prompt_sections: Vec<PromptSection>,
}

#[derive(Clone, Default)]
pub(crate) struct RailResourceRegistry {
    order: Vec<usize>,
    layers: HashMap<usize, RailResourceLayer>,
    tool_baselines: HashMap<String, ToolRegistrationState>,
    prompt_baselines: HashMap<String, Option<PromptSection>>,
}

impl RailResourceRegistry {
    pub(crate) fn register(
        &mut self,
        key: usize,
        rail: &dyn AgentRail,
        abilities: &mut BaseAbilityManager,
        prompts: &mut SystemPromptBuilder,
    ) {
        let tool_cards = rail.tools();
        let tool_instances = rail.tool_instances();
        let prompt_sections = rail.prompt_sections();
        let mut declared_tools = std::collections::HashSet::new();
        for card in &tool_cards {
            declared_tools.insert(card.name().to_owned());
        }
        for tool in &tool_instances {
            declared_tools.insert(tool.card().name().to_owned());
        }
        let mut declared_sections = std::collections::HashSet::new();
        for section in &prompt_sections {
            if !section.name().trim().is_empty() {
                declared_sections.insert(section.name().to_owned());
            }
        }

        for name in declared_tools {
            self.tool_baselines
                .entry(name.clone())
                .or_insert_with(|| abilities.tool_registration_state(&name));
        }
        for name in declared_sections {
            self.prompt_baselines
                .entry(name.clone())
                .or_insert_with(|| prompts.get_section(&name).cloned());
        }

        for card in &tool_cards {
            abilities.add(card.clone());
        }
        for tool in &tool_instances {
            abilities.add_tool(Arc::clone(tool));
        }
        for section in &prompt_sections {
            prompts.add_section(section.clone());
        }

        self.order.retain(|existing| *existing != key);
        self.layers.insert(
            key,
            RailResourceLayer {
                tool_cards,
                tool_instances,
                prompt_sections,
            },
        );
        self.order.push(key);
    }

    pub(crate) fn restore(
        &mut self,
        key: usize,
        abilities: &mut BaseAbilityManager,
        prompts: &mut SystemPromptBuilder,
    ) {
        let Some(layer) = self.layers.remove(&key) else {
            return;
        };
        self.order.retain(|registered| *registered != key);

        let mut tool_names = std::collections::HashSet::new();
        for card in &layer.tool_cards {
            tool_names.insert(card.name().to_owned());
        }
        for tool in &layer.tool_instances {
            tool_names.insert(tool.card().name().to_owned());
        }
        for name in tool_names {
            let baseline = self.tool_baselines.get(&name).cloned().unwrap_or_default();
            abilities.set_tool_registration_state(&name, &baseline);

            for owner in &self.order {
                let Some(active_layer) = self.layers.get(owner) else {
                    continue;
                };
                for card in active_layer
                    .tool_cards
                    .iter()
                    .filter(|card| card.name() == name)
                {
                    abilities.add(card.clone());
                }
                for tool in active_layer
                    .tool_instances
                    .iter()
                    .filter(|tool| tool.card().name() == name)
                {
                    abilities.add_tool(Arc::clone(tool));
                }
            }

            let still_declared = self.order.iter().any(|owner| {
                self.layers.get(owner).is_some_and(|active_layer| {
                    active_layer
                        .tool_cards
                        .iter()
                        .any(|card| card.name() == name)
                        || active_layer
                            .tool_instances
                            .iter()
                            .any(|tool| tool.card().name() == name)
                })
            });
            if !still_declared {
                self.tool_baselines.remove(&name);
            }
        }

        let mut section_names = std::collections::HashSet::new();
        for section in &layer.prompt_sections {
            if !section.name().trim().is_empty() {
                section_names.insert(section.name().to_owned());
            }
        }
        for name in section_names {
            let baseline = self.prompt_baselines.get(&name).cloned().unwrap_or(None);
            match baseline {
                Some(section) => {
                    prompts.add_section(section);
                }
                None => {
                    prompts.remove_section(&name);
                }
            }

            for owner in &self.order {
                if let Some(active_layer) = self.layers.get(owner) {
                    for section in active_layer
                        .prompt_sections
                        .iter()
                        .filter(|section| section.name() == name)
                    {
                        prompts.add_section(section.clone());
                    }
                }
            }

            let still_declared = self.order.iter().any(|owner| {
                self.layers.get(owner).is_some_and(|active_layer| {
                    active_layer
                        .prompt_sections
                        .iter()
                        .any(|section| section.name() == name)
                })
            });
            if !still_declared {
                self.prompt_baselines.remove(&name);
            }
        }
    }
}
