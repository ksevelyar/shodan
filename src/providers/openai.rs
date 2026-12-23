pub(crate) const CONTEXT_BUDGET: u64 = 272_000;

use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::Path,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    Router,
    extract::{OriginalUri, State},
    http::StatusCode,
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

use super::ProviderError;
use crate::application::{ApplicationEvent, ApplicationEventSender, ProviderEvent};

#[derive(Deserialize, Serialize)]
struct Credential {
    #[serde(rename = "type")]
    kind: String,
    access: String,
    refresh: String,
    expires: u64,
    #[serde(rename = "clientId")]
    client_identifier: String,
    scopes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id_token: Option<String>,
}

fn get_current_time() -> Result<u64, ProviderError> {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| ProviderError::NonRecoverableRequest {
            message: format!("Cannot read system time: {error}"),
            cost: None,
        })?;
    u64::try_from(duration.as_millis()).map_err(|error| ProviderError::NonRecoverableRequest {
        message: format!("Invalid system time: {error}"),
        cost: None,
    })
}

fn read_credential(path: &Path) -> Result<Credential, ProviderError> {
    let contents = fs::read(path).map_err(|_| ProviderError::NonRecoverableRequest {
        message: "Cannot read OpenAI credentials. Run shdn login openai".to_owned(),
        cost: None,
    })?;
    let credential: Credential =
        serde_json::from_slice(&contents).map_err(|_| ProviderError::NonRecoverableRequest {
            message: "Invalid OpenAI credentials. Run shdn login openai".to_owned(),
            cost: None,
        })?;
    if credential.kind != "oauth"
        || credential.access.is_empty()
        || credential.refresh.is_empty()
        || credential.client_identifier.is_empty()
        || !credential
            .scopes
            .iter()
            .any(|scope| scope == "chatgpt.tokens.use.direct")
    {
        return Err(ProviderError::NonRecoverableRequest {
            message: "Invalid OpenAI credentials. Run shdn login openai".to_owned(),
            cost: None,
        });
    }
    Ok(credential)
}

fn write_credential(path: &Path, credential: &impl Serialize) -> io::Result<()> {
    let directory = path
        .parent()
        .ok_or_else(|| io::Error::other("credential directory is missing"))?;
    let temporary_path = directory.join(format!(".openai-{}.tmp", uuid::Uuid::new_v4()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let result = (|| {
        let mut file = options.open(&temporary_path)?;
        serde_json::to_writer_pretty(&mut file, credential)?;
        writeln!(file)?;
        file.sync_all()?;
        fs::rename(&temporary_path, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary_path);
    }
    result
}

async fn get_access_token(
    connection: &super::ProviderConnection,
    authentication_address: &str,
    state_directory: &Path,
) -> Result<String, ProviderError> {
    let credential = read_credential(&state_directory.join("openai/authentication.json"))?;
    if credential.expires > get_current_time()? {
        return Ok(credential.access);
    }
    let connection = connection.clone();
    let authentication_address = authentication_address.to_owned();
    let state_directory = state_directory.to_owned();
    tokio::spawn(async move {
        refresh_access_token(&connection, &authentication_address, &state_directory).await
    })
    .await
    .map_err(|error| ProviderError::NonRecoverableRequest {
        message: format!("OpenAI credential task failed: {error}"),
        cost: None,
    })?
}

async fn refresh_access_token(
    connection: &super::ProviderConnection,
    authentication_address: &str,
    state_directory: &Path,
) -> Result<String, ProviderError> {
    let path = state_directory.join("openai/authentication.json");
    let lock_path = state_directory.join("openai.lock");
    let lock = tokio::task::spawn_blocking(move || {
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(lock_path)?;
        file.lock()?;
        Ok::<_, io::Error>(file)
    })
    .await
    .map_err(|error| ProviderError::NonRecoverableRequest {
        message: format!("Cannot lock OpenAI credentials: {error}"),
        cost: None,
    })?
    .map_err(|error| ProviderError::NonRecoverableRequest {
        message: format!("Cannot lock OpenAI credentials: {error}"),
        cost: None,
    })?;
    let mut credential = read_credential(&path)?;
    if credential.expires <= get_current_time()? {
        let body = reqwest::Url::parse_with_params(
            "http://localhost",
            [
                ("grant_type", "refresh_token"),
                ("client_id", credential.client_identifier.as_str()),
                ("refresh_token", credential.refresh.as_str()),
                ("resource", "https://api.openai.com/v1"),
            ],
        )
        .expect("refresh request parameters form a URL")
        .query()
        .expect("refresh request has parameters")
        .to_owned();
        let response = connection
            .send(
                connection
                    .client
                    .post(format!("{authentication_address}/api/accounts/oauth/token"))
                    .header("content-type", "application/x-www-form-urlencoded")
                    .body(body),
            )
            .await?;
        if !response.status().is_success() {
            return Err(ProviderError::NonRecoverableRequest {
                message: format!(
                    "OpenAI credential refresh failed ({}). Run shdn login openai",
                    response.status()
                ),
                cost: None,
            });
        }
        let token: TokenResponse =
            response
                .json()
                .await
                .map_err(|_| ProviderError::NonRecoverableRequest {
                    message: "Invalid OpenAI refresh response. Run shdn login openai".to_owned(),
                    cost: None,
                })?;
        if token.access_token.is_empty() || token.refresh_token.is_empty() || token.expires_in == 0
        {
            return Err(ProviderError::NonRecoverableRequest {
                message: "Invalid OpenAI refresh response. Run shdn login openai".to_owned(),
                cost: None,
            });
        }
        credential.access.clone_from(&token.access_token);
        credential.refresh.clone_from(&token.refresh_token);
        credential.scopes = token.scope.split_whitespace().map(str::to_owned).collect();
        credential.expires = get_current_time()?
            .saturating_add(token.expires_in.saturating_mul(1000))
            .saturating_sub(180_000);
        write_credential(&path, &credential).map_err(|error| {
            ProviderError::NonRecoverableRequest {
                message: format!("Cannot save refreshed OpenAI credentials: {error}"),
                cost: None,
            }
        })?;
        if !credential
            .scopes
            .iter()
            .any(|scope| scope == "chatgpt.tokens.use.direct")
        {
            return Err(ProviderError::NonRecoverableRequest {
                message: "OpenAI plan permission is missing. Run shdn login openai".to_owned(),
                cost: None,
            });
        }
    }
    drop(lock);
    Ok(credential.access)
}

#[derive(Clone)]
pub(crate) struct OpenaiProvider {
    pub address: String,
    pub authentication_address: String,
    pub state_directory: std::path::PathBuf,
}

pub(super) async fn prepare_request(
    connection: &super::ProviderConnection,
    provider: &OpenaiProvider,
    request: &super::ResponseRequest<'_>,
) -> Result<super::HttpRequest, ProviderError> {
    let token = get_access_token(
        connection,
        &provider.authentication_address,
        &provider.state_directory,
    )
    .await?;
    Ok(super::responses::prepare_request(
        connection,
        &provider.address,
        Some(&token),
        request,
        provider,
    ))
}

impl super::responses::ResponsesProvider for OpenaiProvider {
    fn name(&self) -> &'static str {
        "OpenAI"
    }

    fn configure_request(
        &self,
        body: &mut Value,
        thinking_level: Option<crate::settings::ThinkingLevel>,
    ) {
        body["include"] = json!(["reasoning.encrypted_content"]);
        if let Some(thinking_level) = thinking_level {
            body["reasoning"] =
                json!({"effort": thinking_level.as_provider_value(), "summary": "auto"});
        }
    }

    fn describe_http_error(&self, status: reqwest::StatusCode) -> &'static str {
        if status == reqwest::StatusCode::UNAUTHORIZED {
            ". Run shdn login openai"
        } else {
            ""
        }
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
}

pub(crate) fn get_default_definition() -> Value {
    json!({
        "default_model": "gpt-6.1-terra",
        "models": [
            {"name": "gpt-6.1-terra", "thinking_level": "high"},
            {"name": "gpt-6-luna", "thinking_level": "max"}
        ]
    })
}

fn generate_random_value() -> String {
    let mut bytes = [0_u8; 32];
    bytes[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    bytes[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    URL_SAFE_NO_PAD.encode(bytes)
}

struct Authorization {
    code: String,
    client_identifier: String,
}

enum LoginError {
    Recoverable(String),
    NonRecoverable(String),
}

fn parse_redirect(
    input: &str,
    callback_port: u16,
    expected_state: &str,
    expected_client_identifier: Option<&str>,
) -> Result<Authorization, LoginError> {
    let redirect = reqwest::Url::parse(input.trim()).map_err(|_| {
        LoginError::Recoverable("Paste the full callback URL from the browser".to_owned())
    })?;
    if redirect.scheme() != "http"
        || redirect.host_str() != Some("127.0.0.1")
        || redirect.port_or_known_default() != Some(callback_port)
        || redirect.path() != "/auth/callback"
    {
        return Err(LoginError::Recoverable(format!(
            "The redirect URL must start with http://127.0.0.1:{callback_port}/auth/callback"
        )));
    }
    let parameters = redirect
        .query_pairs()
        .collect::<std::collections::HashMap<_, _>>();
    let state = parameters
        .get("state")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| LoginError::Recoverable("Missing OAuth state".to_owned()))?;
    if state.as_ref() != expected_state {
        return Err(LoginError::Recoverable("OAuth state mismatch".to_owned()));
    }
    if let Some(error) = parameters.get("error") {
        return Err(LoginError::NonRecoverable(format!(
            "ChatGPT authorization failed: {error}"
        )));
    }
    let code = parameters
        .get("code")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| LoginError::Recoverable("Missing authorization code".to_owned()))?;
    let returned_client_identifier = parameters
        .get("client_id")
        .filter(|value| !value.trim().is_empty())
        .map(std::convert::AsRef::as_ref);
    if expected_client_identifier.is_some()
        && returned_client_identifier.is_some()
        && expected_client_identifier != returned_client_identifier
    {
        return Err(LoginError::Recoverable(
            "OAuth client ID mismatch".to_owned(),
        ));
    }
    let client_identifier = expected_client_identifier
        .or(returned_client_identifier)
        .ok_or_else(|| LoginError::Recoverable("Missing issued client ID".to_owned()))?;
    Ok(Authorization {
        code: code.to_string(),
        client_identifier: client_identifier.to_owned(),
    })
}

type AuthorizationSender = oneshot::Sender<Result<Authorization, String>>;

#[derive(Clone)]
struct CallbackState {
    callback_port: u16,
    expected_state: String,
    expected_client_identifier: Option<String>,
    result: Arc<Mutex<Option<AuthorizationSender>>>,
}

async fn handle_callback(
    State(state): State<CallbackState>,
    OriginalUri(uri): OriginalUri,
) -> (StatusCode, &'static str) {
    let redirect = format!("http://127.0.0.1:{}{uri}", state.callback_port);
    match parse_redirect(
        &redirect,
        state.callback_port,
        &state.expected_state,
        state.expected_client_identifier.as_deref(),
    ) {
        Ok(authorization) => {
            if let Some(result) = state
                .result
                .lock()
                .expect("callback state is available")
                .take()
            {
                let _ = result.send(Ok(authorization));
            }
            (
                StatusCode::OK,
                "ChatGPT authentication completed. You can close this window.",
            )
        }
        Err(LoginError::NonRecoverable(error)) => {
            if let Some(result) = state
                .result
                .lock()
                .expect("callback state is available")
                .take()
            {
                let _ = result.send(Err(error));
            }
            (StatusCode::BAD_REQUEST, "ChatGPT authentication failed.")
        }
        Err(LoginError::Recoverable(_)) => {
            (StatusCode::BAD_REQUEST, "ChatGPT authentication failed.")
        }
    }
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: String,
    expires_in: u64,
    id_token: String,
    scope: String,
}

async fn verify_identity(
    id_token: &str,
    client_identifier: &str,
    nonce: &str,
    connection: &super::ProviderConnection,
    authentication_address: &str,
) -> Result<String, String> {
    let invalid_identity = || "Invalid OpenAI identity".to_owned();
    let segments = id_token.split('.').collect::<Vec<_>>();
    let [header, claims, signature] = segments.as_slice() else {
        return Err(invalid_identity());
    };
    let header: Value = serde_json::from_slice(
        &URL_SAFE_NO_PAD
            .decode(header)
            .map_err(|_| invalid_identity())?,
    )
    .map_err(|_| invalid_identity())?;
    if header["alg"] != "RS256" {
        return Err(invalid_identity());
    }
    let identifier = header["kid"].as_str().ok_or_else(invalid_identity)?;
    let response = connection
        .send(
            connection
                .client
                .get(format!("{authentication_address}/.well-known/jwks.json")),
        )
        .await
        .map_err(|error| format!("Cannot verify OpenAI identity: {error}"))?;
    if !response.status().is_success() {
        return Err("Cannot fetch OpenAI identity keys".to_owned());
    }
    let keys: Value = response.json().await.map_err(|_| invalid_identity())?;
    let key = keys["keys"]
        .as_array()
        .and_then(|keys| {
            keys.iter()
                .find(|key| key["kid"] == identifier && key["kty"] == "RSA")
        })
        .ok_or_else(invalid_identity)?;
    let modulus = URL_SAFE_NO_PAD
        .decode(key["n"].as_str().ok_or_else(invalid_identity)?)
        .map_err(|_| invalid_identity())?;
    let exponent = URL_SAFE_NO_PAD
        .decode(key["e"].as_str().ok_or_else(invalid_identity)?)
        .map_err(|_| invalid_identity())?;
    let signature = URL_SAFE_NO_PAD
        .decode(signature)
        .map_err(|_| invalid_identity())?;
    let signed_content = format!("{}.{}", segments[0], segments[1]);
    ring::signature::RsaPublicKeyComponents {
        n: &modulus,
        e: &exponent,
    }
    .verify(
        &ring::signature::RSA_PKCS1_2048_8192_SHA256,
        signed_content.as_bytes(),
        &signature,
    )
    .map_err(|_| invalid_identity())?;
    let claims: Value = serde_json::from_slice(
        &URL_SAFE_NO_PAD
            .decode(claims)
            .map_err(|_| invalid_identity())?,
    )
    .map_err(|_| invalid_identity())?;
    let audience_matches = claims["aud"]
        .as_str()
        .is_some_and(|audience| audience == client_identifier)
        || claims["aud"].as_array().is_some_and(|audiences| {
            audiences
                .iter()
                .any(|audience| audience == client_identifier)
        });
    let now = get_current_time().map_err(|error| error.to_string())? / 1000;
    if claims["iss"] != "https://auth.openai.com"
        || claims["nonce"] != nonce
        || !audience_matches
        || claims["exp"]
            .as_u64()
            .is_none_or(|expiration| expiration <= now)
    {
        return Err(invalid_identity());
    }
    claims["sub"]
        .as_str()
        .filter(|subject| !subject.is_empty())
        .map(str::to_owned)
        .ok_or_else(invalid_identity)
}

async fn exchange_authorization(
    authorization: Authorization,
    verifier: &str,
    nonce: &str,
    expected_subject: Option<&str>,
    connection: &super::ProviderConnection,
    authentication_address: &str,
    callback_uri: &str,
) -> Result<Value, String> {
    let resource = "https://api.openai.com/v1";
    let body = reqwest::Url::parse_with_params(
        "http://localhost",
        [
            ("grant_type", "authorization_code"),
            ("client_id", authorization.client_identifier.as_str()),
            ("code", authorization.code.as_str()),
            ("code_verifier", verifier),
            ("redirect_uri", callback_uri),
            ("resource", resource),
        ],
    )
    .map_err(|error| error.to_string())?
    .query()
    .expect("token request has parameters")
    .to_owned();
    let response = connection
        .client
        .post(format!("{authentication_address}/api/accounts/oauth/token"))
        .header("accept", "application/json")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(|error| {
            if connection.proxy.is_some() {
                format!("Token request failed through the configured proxy: {error}")
            } else {
                format!("Token request failed: {error}")
            }
        })?;
    if !response.status().is_success() {
        return Err(format!(
            "Token request failed with status {}",
            response.status()
        ));
    }
    let token: TokenResponse = response
        .json()
        .await
        .map_err(|_| "Invalid token response".to_owned())?;
    let scopes = token.scope.split_whitespace().collect::<Vec<_>>();
    if token.access_token.trim().is_empty()
        || token.refresh_token.trim().is_empty()
        || token.id_token.trim().is_empty()
        || token.expires_in == 0
        || !scopes.contains(&"chatgpt.tokens.use.direct")
    {
        return Err("Invalid token response or missing direct token scope".to_owned());
    }
    let subject = verify_identity(
        &token.id_token,
        &authorization.client_identifier,
        nonce,
        connection,
        authentication_address,
    )
    .await?;
    if expected_subject.is_some_and(|expected| expected != subject) {
        return Err("Invalid OpenAI identity: account does not match the saved account".to_owned());
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_millis();
    let expires = now
        .saturating_add(u128::from(token.expires_in) * 1000)
        .saturating_sub(180_000);
    Ok(
        json!({"type": "oauth", "access": token.access_token, "refresh": token.refresh_token, "expires": expires, "clientId": authorization.client_identifier, "scopes": scopes, "subject": subject, "id_token": token.id_token}),
    )
}

fn get_device_identifier(directory: &Path) -> io::Result<String> {
    let directory = directory.join("openai");
    fs::create_dir_all(&directory)?;
    let path = directory.join("host-id");
    match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(mut file) => writeln!(file, "{}", uuid::Uuid::new_v4())?,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    let identifier = fs::read_to_string(&path)?;
    let identifier = identifier.trim();
    uuid::Uuid::parse_str(identifier)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "host-id must be a UUID"))?;
    Ok(identifier.to_owned())
}

fn save_login(directory: &Path, credential: &Value) -> io::Result<()> {
    write_credential(&directory.join("openai/authentication.json"), credential)?;
    crate::settings::add_provider(directory, "openai", get_default_definition())
}

fn build_authorization_url(
    identifier: &str,
    saved_client_identifier: Option<&str>,
    state: &str,
    challenge: &str,
    nonce: &str,
    callback_uri: &str,
) -> Result<String, String> {
    let host = format!("urn:uuid:{identifier}");
    let mut parameters = vec![
        (
            "client_id",
            saved_client_identifier.unwrap_or("dynamic_agent_client"),
        ),
        ("ext_agent_host_id", host.as_str()),
        ("response_type", "code"),
        ("redirect_uri", callback_uri),
        ("resource", "https://api.openai.com/v1"),
        (
            "scope",
            "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct",
        ),
        ("state", state),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
        ("nonce", nonce),
    ];
    if saved_client_identifier.is_none() {
        parameters.push(("agent_name_hint", "Shodan"));
    }
    reqwest::Url::parse_with_params("https://auth.openai.com/api/accounts/authorize", parameters)
        .map(|url| url.to_string())
        .map_err(|error| error.to_string())
}

pub(crate) async fn perform_login(
    state_directory: &Path,
    mut input: mpsc::UnboundedReceiver<String>,
    events: &ApplicationEventSender,
    connection: &super::ProviderConnection,
    authentication_address: &str,
    clipboard_command: Option<&[String]>,
) -> Result<(), String> {
    let directory = state_directory.to_path_buf();
    let saved_credential = read_credential(&directory.join("openai/authentication.json")).ok();
    let saved_client_identifier = saved_credential
        .as_ref()
        .map(|credential| credential.client_identifier.as_str());
    let identifier = get_device_identifier(&directory).map_err(|error| error.to_string())?;
    let verifier = generate_random_value();
    let verifier_digest = ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(verifier_digest.as_ref());
    let state = generate_random_value();
    let nonce = generate_random_value();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|error| format!("Cannot start login callback: {error}"))?;
    let callback_port = listener
        .local_addr()
        .map_err(|error| format!("Cannot inspect login callback address: {error}"))?
        .port();
    let callback_uri = format!("http://127.0.0.1:{callback_port}/auth/callback");
    let (result, callback) = oneshot::channel();
    let callback_state = CallbackState {
        callback_port,
        expected_state: state.clone(),
        expected_client_identifier: saved_client_identifier.map(str::to_owned),
        result: Arc::new(Mutex::new(Some(result))),
    };
    let router = Router::new()
        .route("/auth/callback", get(handle_callback))
        .with_state(callback_state);
    let server = axum::serve(listener, router);
    let authorization_url = build_authorization_url(
        &identifier,
        saved_client_identifier,
        &state,
        &challenge,
        &nonce,
        &callback_uri,
    )?;
    let copied = crate::clipboard::copy_to_clipboard(&authorization_url, clipboard_command).await;
    let mut message = format!(
        "{authorization_url}\n\n│ Complete sign-in on this machine, or paste the redirect URL below and press Enter."
    );
    if copied {
        message.push_str("\n│ The authorization URL was copied to your clipboard.");
    }
    let _ = events.send(ApplicationEvent::Provider(ProviderEvent::LoginMessage(
        message,
    )));
    let mut callback = callback;
    let mut server = Box::pin(std::future::IntoFuture::into_future(server));
    let authorization = loop {
        tokio::select! {
            result = &mut callback => {
                break result.map_err(|_| "Login callback closed".to_owned())??;
            }
            redirect = input.recv() => {
                let redirect = redirect.ok_or("Login input closed")?;
                match parse_redirect(&redirect, callback_port, &state, saved_client_identifier) {
                    Ok(authorization) => break authorization,
                    Err(LoginError::Recoverable(error)) => {
                        let _ = events
                            .send(ApplicationEvent::Provider(ProviderEvent::LoginMessage(error)));
                    }
                    Err(LoginError::NonRecoverable(error)) => return Err(error),
                }
            }
            result = &mut server => {
                let error = result.err().map_or_else(
                    || "server closed".to_owned(),
                    |error| error.to_string(),
                );
                return Err(format!("Login callback failed: {error}"));
            }
        }
    };
    let credential = exchange_authorization(
        authorization,
        &verifier,
        &nonce,
        saved_credential
            .as_ref()
            .and_then(|credential| credential.subject.as_deref()),
        connection,
        authentication_address,
        &callback_uri,
    )
    .await?;
    save_login(&directory, &credential).map_err(|error| error.to_string())?;
    Ok(())
}
