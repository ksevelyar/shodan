use serde_json::{Value, json};

use super::{ProviderConnection, ProviderError, responses};
use crate::providers::ThinkingLevel;

#[derive(Clone)]
pub(super) struct RadianceProvider {
    pub address: String,
}

impl RadianceProvider {
    pub(super) async fn fetch_context_budget(
        &self,
        connection: &ProviderConnection,
        model: &str,
    ) -> Option<u64> {
        let mut url = reqwest::Url::parse(&self.address).ok()?;
        url.path_segments_mut()
            .ok()?
            .pop_if_empty()
            .extend(["v1", "models", model]);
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
            .get("max_model_len")?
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

impl responses::ResponsesProvider for RadianceProvider {
    fn name(&self) -> &'static str {
        "radiance"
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

    fn classify_incomplete_stream(&self) -> ProviderError {
        ProviderError::NonRecoverableRequest {
            message: "response stream ended before completion".to_owned(),
            cost: None,
        }
    }
}
