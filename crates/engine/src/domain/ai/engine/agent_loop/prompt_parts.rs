/// Intermediate strings while the system prompt is assembled.
#[derive(Default)]
pub struct PromptParts {
    pub is_chat_req: bool,
    pub base_prompt_template: &'static str,
    pub rules_text: String,
    pub workflows_text: String,
    pub cursorrules_text: String,
    pub base_prompt: String,
    pub base_template: String,
    pub mode_instruction: String,
    pub cyber_instruction: String,
    pub fs_awareness: String,
    pub dynamic_env_context: String,
    pub system_prompt: String,
}
