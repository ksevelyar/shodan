use super::{TestApplication, read_screen};
use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
    routing::{get, post},
};
use serde_json::{Value, json};
use std::{
    collections::{HashSet, VecDeque},
    ops::{Deref, DerefMut, Range},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    net::TcpListener,
    sync::{mpsc, oneshot},
    time::timeout,
};
use tokio_stream::wrappers::ReceiverStream;

pub struct CapturedRequest {
    pub headers: HeaderMap,
    pub body: Value,
    pub raw_body: Bytes,
    pub(super) response_chunks: mpsc::Sender<Result<String, std::io::Error>>,
    response: Option<PendingResponse>,
}

pub struct RecordedProvider;

impl RecordedProvider {
    pub fn build_llama() -> ProviderBuilder {
        ProviderBuilder::new(ProviderKind::Llama)
    }

    pub fn build_radiance() -> ProviderBuilder {
        ProviderBuilder::new(ProviderKind::Radiance)
    }

    pub fn build_strata() -> ProviderBuilder {
        ProviderBuilder::new(ProviderKind::Strata)
    }

    pub fn build_openai() -> ProviderBuilder {
        ProviderBuilder::new(ProviderKind::Openai)
    }

    pub fn build_openrouter() -> ProviderBuilder {
        ProviderBuilder::new(ProviderKind::Openrouter)
    }
}

async fn refresh_openai_credentials(body: String) -> (axum::http::StatusCode, Json<Value>) {
    let (status, response) = if body.contains("client_id=invalid-client") {
        (
            axum::http::StatusCode::BAD_REQUEST,
            include_str!("../fixtures/openai/authentication/refresh-error.json"),
        )
    } else if body.contains("grant_type=authorization_code") {
        (
            axum::http::StatusCode::OK,
            include_str!("../fixtures/openai/authentication/login.json"),
        )
    } else {
        (
            axum::http::StatusCode::OK,
            include_str!("../fixtures/openai/authentication/refresh.json"),
        )
    };
    (
        status,
        Json(serde_json::from_str(response).expect("the recorded token response is valid JSON")),
    )
}

pub async fn receive_request(requests: &mut mpsc::Receiver<CapturedRequest>) -> CapturedRequest {
    let request_timeout = Duration::from_secs(5);
    timeout(request_timeout, requests.recv())
        .await
        .expect("the application sends a request to the model")
        .expect("the mock server remains available")
}

pub async fn interrupt_response(request: &CapturedRequest) {
    request
        .response_chunks
        .send(Err(std::io::Error::other("connection interrupted")))
        .await
        .expect("the application receives the interruption");
}

pub fn get_working_directory_message() -> String {
    format!(
        "Current working directory: {}",
        std::env::current_dir()
            .expect("the current directory is accessible")
            .display()
    )
}

pub fn assert_received_messages(request: &CapturedRequest, messages: &[(&str, &str)]) {
    let instructions = messages
        .iter()
        .filter(|(role, _)| *role == "system")
        .map(|(_, content)| *content)
        .collect::<String>();
    assert_eq!(request.body["instructions"], instructions);
    let input = messages
        .iter()
        .filter(|(role, _)| *role != "system")
        .map(|(role, content)| json!({"role": role, "content": content}))
        .collect::<Vec<_>>();
    assert_eq!(request.body["input"], json!(input));
}

pub async fn wait_for_response_disconnect(request: &CapturedRequest) {
    let disconnect_timeout = Duration::from_secs(5);
    timeout(disconnect_timeout, request.response_chunks.closed())
        .await
        .expect("the application disconnects from the response");
}

#[derive(Clone, Copy)]
enum ProviderKind {
    Llama,
    Radiance,
    Strata,
    Openai,
    Openrouter,
}

struct ResponsePlan {
    status: StatusCode,
    chunks: VecDeque<String>,
    complete: bool,
}

struct PendingResponse {
    head: Option<oneshot::Sender<()>>,
    chunks: VecDeque<String>,
    complete: bool,
}

pub struct ProviderBuilder {
    kind: ProviderKind,
    responses: VecDeque<ResponsePlan>,
}

impl ProviderBuilder {
    fn new(kind: ProviderKind) -> Self {
        Self {
            kind,
            responses: VecDeque::new(),
        }
    }

    pub fn with_response(mut self, response: &str) -> Self {
        self.responses.push_back(ResponsePlan {
            status: StatusCode::OK,
            chunks: VecDeque::from([response.to_owned()]),
            complete: true,
        });
        self
    }

    pub fn with_partial_response(
        mut self,
        response: &str,
        ranges: impl IntoIterator<Item = Range<usize>>,
    ) -> Self {
        let mut end = 0;
        let chunks = ranges
            .into_iter()
            .map(|range| {
                assert_eq!(range.start, end, "response ranges are contiguous");
                let chunk = response
                    .get(range.clone())
                    .expect("response ranges are within the recording");
                end = range.end;
                chunk.to_owned()
            })
            .collect::<VecDeque<_>>();
        assert!(!chunks.is_empty(), "a partial response has ranges");
        self.responses.push_back(ResponsePlan {
            status: StatusCode::OK,
            chunks,
            complete: end == response.len(),
        });
        self
    }

    pub fn with_error_response(mut self, status: StatusCode, response: &str) -> Self {
        self.responses.push_back(ResponsePlan {
            status,
            chunks: VecDeque::from([response.to_owned()]),
            complete: true,
        });
        self
    }

    pub async fn start(self) -> (String, ProviderHandle) {
        self.start_with_delivery(false).await
    }

    pub async fn start_paused(self) -> (String, ProviderHandle) {
        self.start_with_delivery(true).await
    }

    async fn start_with_delivery(self, paused: bool) -> (String, ProviderHandle) {
        let (sender, requests) = mpsc::channel(128);
        let failure = Arc::new(Mutex::new(None));
        let state = ReplayState {
            requests: sender,
            responses: Arc::new(Mutex::new(self.responses)),
            failure: Arc::clone(&failure),
            loaded_models: Arc::new(Mutex::new(HashSet::new())),
            paused,
        };
        let router = match self.kind {
            ProviderKind::Llama => Router::new()
                .route("/v1/responses", post(replay_response))
                .route("/props", get(replay_llama_metadata)),
            ProviderKind::Radiance => Router::new()
                .route("/v1/responses", post(replay_response))
                .route("/v1/models/{model}", get(replay_radiance_metadata)),
            ProviderKind::Strata => Router::new()
                .route("/v1/responses", post(replay_response))
                .route("/v1/models/{model}", get(replay_strata_metadata)),
            ProviderKind::Openai => Router::new()
                .route("/v1/responses", post(replay_response))
                .route(
                    "/api/accounts/oauth/token",
                    post(refresh_openai_credentials),
                ),
            ProviderKind::Openrouter => Router::new()
                .route("/v1/responses", post(replay_response))
                .route("/v1/models", get(replay_openrouter_metadata)),
        }
        .with_state(state)
        .layer(DefaultBodyLimit::disable());
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("the mock server binds to a local port");
        let address = listener
            .local_addr()
            .expect("the mock server has an address");
        let task = tokio::spawn(async move {
            axum::serve(listener, router)
                .await
                .expect("the mock server serves requests");
        });
        (
            format!("http://{address}"),
            ProviderHandle {
                requests,
                failure,
                task,
            },
        )
    }
}

#[derive(Clone)]
struct ReplayState {
    requests: mpsc::Sender<CapturedRequest>,
    responses: Arc<Mutex<VecDeque<ResponsePlan>>>,
    failure: Arc<Mutex<Option<String>>>,
    loaded_models: Arc<Mutex<HashSet<String>>>,
    paused: bool,
}

pub struct ProviderHandle {
    requests: mpsc::Receiver<CapturedRequest>,
    failure: Arc<Mutex<Option<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Deref for ProviderHandle {
    type Target = mpsc::Receiver<CapturedRequest>;

    fn deref(&self) -> &Self::Target {
        &self.requests
    }
}

impl DerefMut for ProviderHandle {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.requests
    }
}

impl Drop for ProviderHandle {
    fn drop(&mut self) {
        self.task.abort();
        if !std::thread::panicking() {
            let failure = self
                .failure
                .lock()
                .expect("the mock server state is not poisoned");
            assert!(
                failure.is_none(),
                "{}",
                failure.as_deref().unwrap_or_default()
            );
        }
    }
}

async fn replay_llama_metadata(
    State(server): State<ReplayState>,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> (StatusCode, &'static str) {
    let is_loaded = query.get("model").is_some_and(|model| {
        model == "inkling2-code"
            && server
                .loaded_models
                .lock()
                .expect("the mock server state is not poisoned")
                .contains(model)
    });
    if is_loaded {
        (
            StatusCode::OK,
            include_str!("../fixtures/llama/inkling-props.json"),
        )
    } else {
        (StatusCode::NOT_FOUND, "")
    }
}

async fn replay_radiance_metadata(
    axum::extract::Path(model): axum::extract::Path<String>,
) -> (StatusCode, &'static str) {
    match model.as_str() {
        "inkling2-code" => (
            StatusCode::OK,
            include_str!("../fixtures/radiance/inkling-model.json"),
        ),
        "qwen4-code" => (
            StatusCode::OK,
            include_str!("../fixtures/radiance/qwen-model.json"),
        ),
        _ => (StatusCode::NOT_FOUND, ""),
    }
}

async fn replay_strata_metadata() -> &'static str {
    include_str!("../fixtures/strata/model.json")
}

async fn replay_openrouter_metadata() -> &'static str {
    include_str!("../fixtures/openrouter/models.json")
}

fn reject_request(server: &ReplayState, failure: String) -> Response {
    let mut recorded_failure = server
        .failure
        .lock()
        .expect("the mock server state is not poisoned");
    if recorded_failure.is_none() {
        *recorded_failure = Some(failure);
    }
    Response::builder()
        .status(StatusCode::INTERNAL_SERVER_ERROR)
        .body(Body::empty())
        .expect("the error response is valid")
}

async fn replay_response(
    State(server): State<ReplayState>,
    headers: HeaderMap,
    raw_body: Bytes,
) -> Response {
    let body = match serde_json::from_slice::<Value>(&raw_body) {
        Ok(body) => body,
        Err(error) => {
            return reject_request(&server, format!("invalid model request JSON: {error}"));
        }
    };
    if let Some(model) = body.get("model").and_then(Value::as_str) {
        server
            .loaded_models
            .lock()
            .expect("the mock server state is not poisoned")
            .insert(model.to_owned());
    }
    let plan = server
        .responses
        .lock()
        .expect("the mock server state is not poisoned")
        .pop_front();
    let Some(mut plan) = plan else {
        return reject_request(&server, format!("unexpected model request: {body}"));
    };
    let (response_chunks, receiver) = mpsc::channel(8);
    let (head, release) = oneshot::channel();
    let captured_chunks = if server.paused || !plan.complete {
        response_chunks.clone()
    } else {
        mpsc::channel(1).0
    };
    let request = CapturedRequest {
        headers,
        body,
        raw_body,
        response_chunks: captured_chunks,
        response: server.paused.then(|| PendingResponse {
            head: Some(head),
            chunks: std::mem::take(&mut plan.chunks),
            complete: plan.complete,
        }),
    };
    let _ = server.requests.send(request).await;
    if server.paused {
        if release.await.is_err() {
            return Response::builder()
                .status(StatusCode::INTERNAL_SERVER_ERROR)
                .body(Body::empty())
                .expect("the error response is valid");
        }
    } else {
        tokio::spawn(async move {
            for chunk in plan.chunks {
                if response_chunks.send(Ok(chunk)).await.is_err() {
                    return;
                }
            }
        });
    }
    let mut response = Response::builder()
        .status(plan.status)
        .body(Body::from_stream(ReceiverStream::new(receiver)))
        .expect("the recorded response is valid");
    if plan.status.is_success() {
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/event-stream"),
        );
    }
    response
}

pub async fn send_response(request: &mut CapturedRequest) {
    let response = request.response.as_mut().expect("the provider is paused");
    if let Some(head) = response.head.take() {
        head.send(()).expect("the provider is waiting to respond");
    }
    let chunk = response
        .chunks
        .pop_front()
        .expect("the response has another range");
    request
        .response_chunks
        .send(Ok(chunk))
        .await
        .expect("the application receives the recorded response");
    if response.complete && response.chunks.is_empty() {
        close_response(request);
    }
}

pub fn close_response(request: &mut CapturedRequest) {
    let (sender, _) = mpsc::channel(1);
    request.response_chunks = sender;
    request.response = None;
}

pub async fn receive_request_or_error(
    requests: &mut mpsc::Receiver<CapturedRequest>,
    application: &mut TestApplication,
) -> CapturedRequest {
    tokio::select! {
        request = receive_request(requests) => request,
        screen = application.wait_for_screen(|screen| read_screen(screen).contains("Request failed:")) => {
            panic!("{}", read_screen(&screen));
        }
    }
}
