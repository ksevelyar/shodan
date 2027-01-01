use serde_json::{Value, json};

use super::{HttpRequest, ProviderConnection, ProviderError, ResponseRequest, responses};
use crate::providers::ThinkingLevel;

#[derive(Clone)]
pub(super) struct OpenrouterProvider {
    pub address: String,
    pub api_key: Option<String>,
}

impl OpenrouterProvider {
    pub(super) async fn fetch_context_budget(
        &self,
        connection: &ProviderConnection,
        model: &str,
    ) -> Option<u64> {
        let response = connection
            .client
            .get(format!("{}/v1/models", self.address))
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?;
        let metadata: Value = response.json().await.ok()?;
        metadata
            .get("data")?
            .as_array()?
            .iter()
            .find(|entry| entry.get("id").and_then(Value::as_str) == Some(model))?
            .get("context_length")?
            .as_u64()
            .filter(|budget| *budget > 0)
    }

    pub(super) fn prepare_request(
        &self,
        connection: &ProviderConnection,
        request: &ResponseRequest<'_>,
    ) -> Result<HttpRequest, ProviderError> {
        let token = self
            .api_key
            .clone()
            .or_else(|| std::env::var("OPENROUTER_API_KEY").ok())
            .filter(|key| !key.trim().is_empty())
            .ok_or_else(|| ProviderError::NonRecoverableRequest {
                message: "Set OPENROUTER_API_KEY to use OpenRouter".to_owned(),
                cost: None,
            })?;
        Ok(responses::prepare_request(
            connection,
            &self.address,
            Some(&token),
            request,
            self,
        ))
    }
}

impl responses::ResponsesProvider for OpenrouterProvider {
    fn name(&self) -> &'static str {
        "OpenRouter"
    }

    fn configure_request(&self, body: &mut Value, thinking_level: Option<ThinkingLevel>) {
        if let Some(thinking_level) = thinking_level {
            body["reasoning"] = json!({"effort": thinking_level.as_provider_value()});
        }
    }

    fn describe_http_error(&self, status: reqwest::StatusCode) -> &'static str {
        match status {
            reqwest::StatusCode::UNAUTHORIZED => ". Check OPENROUTER_API_KEY",
            reqwest::StatusCode::PAYMENT_REQUIRED => ". Check your OpenRouter credits",
            _ => "",
        }
    }

    fn classify_http_error(
        &self,
        status: reqwest::StatusCode,
        error: ProviderError,
    ) -> ProviderError {
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
            ProviderError::RecoverableRequest {
                message: error.to_string(),
                cost: None,
            }
        } else {
            error
        }
    }

    fn get_cost(&self, cost: Option<f64>) -> Option<f64> {
        cost
    }
}
