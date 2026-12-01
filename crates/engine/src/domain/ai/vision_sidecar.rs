//! Vision-capable model detection.

pub fn is_vision_capable_model(model: &str) -> bool {
    let m = model.to_lowercase();
    if m.contains("gemma4") || m.contains("gemma-4") {
        return true;
    }
    if (m.contains("gemma3") || m.contains("gemma-3")) && m.contains("vision") {
        return true;
    }
    if m.contains("llava") || m.contains("bakllava") || m.contains("moondream") {
        return true;
    }
    if m.contains("minicpm-v") || m.contains("mimo-vl") {
        return true;
    }
    if (m.contains("qwen") && m.contains("-vl")) || m.contains("qwen-vl") || m.contains("qwen2.5vl") {
        return true;
    }
    if m.contains("phi") && m.contains("vision") {
        return true;
    }
    if m.contains("nemotron") && m.contains("vl") {
        return true;
    }
    false
}
