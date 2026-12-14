use serde_json::{Value, json};

use super::{ProviderConnection, ProviderError, responses};
use crate::settings::ThinkingLevel;

pub(crate) fn get_default_definition() -> Value {
    json!({
        "address": "http://127.0.0.1:8080",
        "default_model": "Inkling-2-Mini-UD-IQ3_XXS",
        "models": [{"name": "Inkling-2-Mini-UD-IQ3_XXS", "thinking_level": "low"}]
    })
}

#[derive(Clone)]
pub(super) struct LlamaProvider {
    pub address: String,
}

impl LlamaProvider {
    pub(super) async fn fetch_context_budget(
        &self,
        connection: &ProviderConnection,
        model: &str,
    ) -> Option<u64> {
        let mut url = reqwest::Url::parse(&format!("{}/props", self.address)).ok()?;
        url.query_pairs_mut()
            .append_pair("model", model)
            .append_pair("autoload", "false");
        let response = connection
            .client
            .get(url)
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?;
        let metadata: Value = response.json().await.ok()?;
        metadata
            .get("default_generation_settings")?
            .get("n_ctx")?
            .as_u64()
            .filter(|budget| *budget > 0)
    }

    pub(super) fn prepare_request(
        &self,
        connection: &ProviderConnection,
        request: &super::ResponseRequest<'_>,
    ) -> super::HttpRequest {
        responses::prepare_request(connection, &self.address, None, request, self)
    }
}

impl responses::ResponsesProvider for LlamaProvider {
    fn name(&self) -> &'static str {
        "llama"
    }

    fn configure_request(&self, body: &mut Value, thinking_level: Option<ThinkingLevel>) {
        if let Some(thinking_level) = thinking_level {
            body["reasoning"] = json!({"effort": thinking_level.as_provider_value()});
        }
    }

    fn describe_http_error(&self, _status: reqwest::StatusCode) -> &'static str {
        ""
    }

    fn classify_http_error(
        &self,
        _status: reqwest::StatusCode,
        error: ProviderError,
    ) -> ProviderError {
        error
    }

    fn get_cost(&self, _cost: Option<f64>) -> Option<f64> {
        None
    }

    fn retains_provider_items(&self) -> bool {
        false
    }

    fn classify_incomplete_stream(&self) -> ProviderError {
        ProviderError::NonRecoverableRequest {
            message: "response stream ended before completion".to_owned(),
            cost: None,
        }
    }
}
