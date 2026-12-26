//! What a model can see.

fn lists(modalities: &[String], kind: &str) -> bool {
    modalities.iter().any(|modality| modality == kind)
}

/// Explicit catalog capability; a false override wins over listed modalities.
pub fn has_vision(vision: Option<bool>, input: Option<&[String]>) -> bool {
    vision.unwrap_or_else(|| input.is_some_and(|input| lists(input, "image")))
}

/// Unknown or empty modalities do not rule images out.
pub fn accepts_images(input: Option<&[String]>) -> bool {
    input.is_none_or(|input| input.is_empty() || lists(input, "image"))
}

/// Sees images and can answer in text.
pub fn can_describe_images(
    vision: Option<bool>,
    input: Option<&[String]>,
    output: Option<&[String]>,
) -> bool {
    has_vision(vision, input)
        && output.is_none_or(|output| output.is_empty() || lists(output, "text"))
}
