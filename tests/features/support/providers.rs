use super::{TestApplication, read_screen};
use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
    routing::{get, post},
};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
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
}

#[derive(Default)]
pub struct RecordedProvider {
    pub(super) model_streams: Vec<(&'static str, VecDeque<String>)>,
    error_response: Option<ErrorResponse>,
    context_metadata: bool,
}

impl RecordedProvider {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_context_metadata(mut self) -> Self {
        self.context_metadata = true;
        self
    }

    pub fn with_error_response(
        mut self,
        status: StatusCode,
        body: &'static str,
        release: oneshot::Receiver<()>,
    ) -> Self {
        self.error_response = Some(ErrorResponse {
            status,
            body,
            release,
        });
        self
    }

    pub async fn start(self) -> (String, mpsc::Receiver<CapturedRequest>) {
        self.start_at_path("/v1/chat/completions").await
    }

    pub async fn start_openai(self) -> (String, mpsc::Receiver<CapturedRequest>) {
        self.start_at_path("/v1/responses").await
    }

    async fn start_at_path(self, path: &str) -> (String, mpsc::Receiver<CapturedRequest>) {
        let (requests, receiver) = mpsc::channel(8);
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("the mock server binds to a local port");
        let address = listener
            .local_addr()
            .expect("the mock server has a local address");
        let mut router = Router::new().route(path, post(stream_response));
        if self.context_metadata {
            router = router.route("/props", get(context_metadata));
        }
        let router = router
            .route(
                "/api/accounts/oauth/token",
                post(refresh_openai_credentials),
            )
            .with_state(ProviderState {
                requests,
                error_response: Arc::new(Mutex::new(self.error_response)),
                model_streams: Arc::new(Mutex::new(self.model_streams)),
            });
        tokio::spawn(async move {
            axum::serve(listener, router)
                .await
                .expect("the mock server serves requests");
        });
        (format!("http://{address}"), receiver)
    }
}

async fn context_metadata(uri: axum::http::Uri) -> &'static str {
    assert_eq!(
        uri.query(),
        Some("model=Inkling-2-Mini-UD-IQ3_XXS&autoload=false")
    );
    include_str!("../fixtures/llama/inkling-props.json")
}

async fn refresh_openai_credentials(body: String) -> (axum::http::StatusCode, Json<Value>) {
    let (status, response) = if body.contains("client_id=invalid-client") {
        (
            axum::http::StatusCode::BAD_REQUEST,
            include_str!("../fixtures/openai/refresh-error.json"),
        )
    } else if body.contains("grant_type=authorization_code") {
        (
            axum::http::StatusCode::OK,
            include_str!("../fixtures/openai/login.json"),
        )
    } else {
        (
            axum::http::StatusCode::OK,
            include_str!("../fixtures/openai/refresh.json"),
        )
    };
    (
        status,
        Json(serde_json::from_str(response).expect("the recorded token response is valid JSON")),
    )
}

type RecordedStreams = Vec<(&'static str, VecDeque<String>)>;

struct ErrorResponse {
    status: StatusCode,
    body: &'static str,
    release: oneshot::Receiver<()>,
}

#[derive(Clone)]
struct ProviderState {
    requests: mpsc::Sender<CapturedRequest>,
    error_response: Arc<Mutex<Option<ErrorResponse>>>,
    model_streams: Arc<Mutex<RecordedStreams>>,
}

async fn stream_response(
    State(server): State<ProviderState>,
    headers: HeaderMap,
    raw_body: Bytes,
) -> Response {
    let body: Value = serde_json::from_slice(&raw_body).expect("the request body is valid JSON");
    let requested_model = body["model"]
        .as_str()
        .expect("the chat request names a model");
    let stream_fixture = server
        .model_streams
        .lock()
        .expect("the mock server state is not poisoned")
        .iter_mut()
        .find(|(streamed_model, _)| *streamed_model == requested_model)
        .and_then(|(_, streams)| streams.pop_front());
    let (response_chunks, receiver) = mpsc::channel::<Result<String, std::io::Error>>(8);
    let captured_request = CapturedRequest {
        response_chunks: response_chunks.clone(),
        headers,
        body,
        raw_body,
    };
    server
        .requests
        .send(captured_request)
        .await
        .expect("the feature test receives model requests");
    if let Some(stream_path) = stream_fixture {
        tokio::spawn(async move {
            stream_recorded_events(&response_chunks, &stream_path).await;
        });
    }
    let error_response = server
        .error_response
        .lock()
        .expect("the mock server state is not poisoned")
        .take();
    if let Some(error_response) = error_response {
        error_response
            .release
            .await
            .expect("the feature test releases the error response");
        return Response::builder()
            .status(error_response.status)
            .body(Body::from(error_response.body))
            .expect("the recorded error response is valid");
    }
    let stream = ReceiverStream::new(receiver);
    let mut response = Response::new(Body::from_stream(stream));
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    response
}

async fn stream_recorded_events(
    response_chunks: &mpsc::Sender<Result<String, std::io::Error>>,
    stream_path: &str,
) {
    let response = std::fs::read_to_string(stream_path)
        .expect("the scenario has a recorded provider response");
    let event_delay = Duration::from_millis(5);
    let mut events = response.split("\n\n").peekable();
    while let Some(event) = events.next() {
        let mut recorded_event = event.to_owned();
        if events.peek().is_some() {
            recorded_event.push_str("\n\n");
        }
        if response_chunks.send(Ok(recorded_event)).await.is_err() {
            return;
        }
        tokio::time::sleep(event_delay).await;
    }
}

pub async fn receive_request(requests: &mut mpsc::Receiver<CapturedRequest>) -> CapturedRequest {
    let request_timeout = Duration::from_secs(5);
    timeout(request_timeout, requests.recv())
        .await
        .expect("the application sends a request to the model")
        .expect("the mock server remains available")
}

pub async fn send_response_bytes(request: &CapturedRequest, response: &str) {
    request
        .response_chunks
        .send(Ok(response.to_owned()))
        .await
        .expect("the application receives the recorded response");
}

pub async fn interrupt_response(request: &CapturedRequest) {
    request
        .response_chunks
        .send(Err(std::io::Error::other("connection interrupted")))
        .await
        .expect("the application receives the interruption");
}

impl RecordedProvider {
    pub fn mock_stream(mut self, model: &'static str, stream_path: &str) -> Self {
        match self
            .model_streams
            .iter_mut()
            .find(|(streamed_model, _)| *streamed_model == model)
        {
            Some((_, streams)) => streams.push_back(stream_path.to_owned()),
            None => self
                .model_streams
                .push((model, VecDeque::from([stream_path.to_owned()]))),
        }
        self
    }
}

pub fn assert_received_messages(request: &CapturedRequest, messages: &[(&str, &str)]) {
    let messages = messages
        .iter()
        .map(|(role, content)| json!({"role": role, "content": content}))
        .collect::<Vec<_>>();
    assert_eq!(request.body["messages"], json!(messages));
}

pub async fn send_recorded_response(request: &CapturedRequest) {
    send_response_bytes(
        request,
        include_str!("../fixtures/llama/chat/lfm3-asteroids-plan.txt"),
    )
    .await;
}

fn split_recorded_response() -> (&'static str, &'static str) {
    let response = include_str!("../fixtures/llama/chat/lfm3-asteroids-plan.txt");
    let content_start = response
        .find("\"content\":\"")
        .expect("the response has content");
    let content_event_end = response[content_start..]
        .find("\n\n")
        .expect("the content event ends")
        + content_start
        + 2;
    response.split_at(content_event_end)
}

pub async fn send_initial_recorded_response(request: &CapturedRequest) {
    send_response_bytes(request, split_recorded_response().0).await;
}

pub async fn send_remaining_recorded_response(request: &CapturedRequest) {
    send_response_bytes(request, split_recorded_response().1).await;
}

pub async fn wait_for_response_disconnect(request: &CapturedRequest) {
    let disconnect_timeout = Duration::from_secs(5);
    timeout(disconnect_timeout, request.response_chunks.closed())
        .await
        .expect("the application disconnects from the response");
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
