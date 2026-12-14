//! The provider-neutral model call, exactly as it travels over RPC
//! (`ModelRequest` in `shared/contracts/RPC.md`).

use serde::{Deserialize, Serialize};

/// One model call: a system prompt, one user message and its limits.
///
/// Host adapters run it themselves (`transform.prepare` → `$.model.complete`);
/// other providers run it in-process through [`crate::Provider::complete`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ModelRequest {
    pub system: String,
    pub prompt: String,
    pub max_tokens: u32,
    pub model: String,
    pub timeout_ms: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serialises_to_the_rpc_shape() {
        // g i v e n
        let req = ModelRequest {
            system: "s".into(),
            prompt: "p".into(),
            max_tokens: 10,
            model: "haiku".into(),
            timeout_ms: 500,
        };
        // w h e n
        let json = serde_json::to_value(&req).unwrap();
        let back: ModelRequest = serde_json::from_value(json.clone()).unwrap();
        // t h e n
        assert_eq!(
            json,
            serde_json::json!({"system":"s","prompt":"p","max_tokens":10,"model":"haiku","timeout_ms":500})
        );
        assert_eq!(back, req);
    }
}
