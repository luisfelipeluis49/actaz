use serde::{Deserialize, Serialize};

/// How strong, and how costly, the model for a request is. A firm may set the highest one it pays for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelTier {
    Fast,
    Balanced,
    Reasoning,
}
