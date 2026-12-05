#[path = "../tests/features/support.rs"]
pub mod support;

use std::{
    path::Path,
    time::{Duration, Instant},
};

use criterion::{BenchmarkId, Criterion, criterion_group};
use crossterm::event::{MouseButton, MouseEventKind};
use serde_json::json;
use support::{
    CapturedRequest, RecordedProvider, TestApplication, read_bottom_line, read_screen,
    receive_request, send_response_bytes,
};

#[derive(Clone, Copy)]
enum RecordedConversation {
    Chat,
    Read,
    TechnicalDebt,
    TechnicalDebtReads,
}

struct Conversation {
    application: TestApplication,
    _home: tempfile::TempDir,
    scroll_up: bool,
    _pending_request: Option<CapturedRequest>,
}

impl Conversation {
    async fn build(turns: usize, recording: RecordedConversation) -> Self {
        let openai = matches!(
            recording,
            RecordedConversation::TechnicalDebt | RecordedConversation::TechnicalDebtReads
        );
        let provider = RecordedProvider::new();
        let (address, mut requests) = if openai {
            provider.start_openai().await
        } else {
            provider.start().await
        };
        let home = tempfile::tempdir().expect("the benchmark home can be created");
        let snapshot = support::build_app_snapshot(home.path());
        if openai {
            snapshot.build_openai(&address)
        } else {
            snapshot.build_llama(&address)
        }
        .write()
        .expect("the benchmark snapshot can be written");
        let mut application = support::build_test_app(home.path())
            .with_arguments(&["--tools", "bash,ls,read"])
            .run();
        application.wait_for_next_frame().await;
        let mut pending_request = None;
        for _ in 0..turns {
            let prompt = if openai {
                "what do you think is biggest tech debt? write plan with all details"
            } else {
                "a"
            };
            application.send_message(prompt);
            let responses: &[&str] = match recording {
                RecordedConversation::Chat => &[include_str!(
                    "../tests/features/fixtures/llama/chat/lfm3-asteroids-plan.txt"
                )],
                RecordedConversation::Read => &[
                    include_str!(
                        "../tests/features/fixtures/llama/tools/user_reads_file/response-1.txt"
                    ),
                    include_str!(
                        "../tests/features/fixtures/llama/tools/user_reads_file/response-2.txt"
                    ),
                ],
                RecordedConversation::TechnicalDebt => &[
                    include_str!("fixtures/technical_debt/response-1.txt"),
                    include_str!("fixtures/technical_debt/response-2.txt"),
                    include_str!("fixtures/technical_debt/response-3.txt"),
                    include_str!("fixtures/technical_debt/response-4.txt"),
                    include_str!("fixtures/technical_debt/response-5.txt"),
                    include_str!("fixtures/technical_debt/response-6.txt"),
                ],
                RecordedConversation::TechnicalDebtReads => {
                    &[include_str!("fixtures/technical_debt/response-3.txt")]
                }
            };
            for (position, response) in responses.iter().enumerate() {
                let request = receive_request(&mut requests).await;
                if matches!(recording, RecordedConversation::TechnicalDebt) && position == 5 {
                    let results = request.body["input"]
                        .as_array()
                        .expect("the recorded conversation has input")
                        .iter()
                        .filter(|item| item["type"] == "function_call_output")
                        .count();
                    assert_eq!(results, 15);
                }
                send_response_bytes(&request, response).await;
            }
            if matches!(recording, RecordedConversation::TechnicalDebtReads) {
                let request = receive_request(&mut requests).await;
                let results = request.body["input"]
                    .as_array()
                    .expect("the recorded conversation has input")
                    .iter()
                    .filter(|item| item["type"] == "function_call_output")
                    .count();
                assert_eq!(results, 5);
                application.wait_for_next_frame().await;
                pending_request = Some(request);
            } else {
                application
                    .wait_for_screen(|screen| read_bottom_line(screen).contains('⏱'))
                    .await;
            }
        }
        Self {
            application,
            _home: home,
            scroll_up: true,
            _pending_request: pending_request,
        }
    }

    async fn scroll(&mut self) {
        let kind = if self.scroll_up {
            MouseEventKind::ScrollUp
        } else {
            MouseEventKind::ScrollDown
        };
        self.scroll_up = !self.scroll_up;
        self.application.scroll_mouse(kind, 10, 10);
        tokio::time::timeout(
            Duration::from_secs(5),
            self.application.wait_for_next_frame(),
        )
        .await
        .expect("scrolling produces a frame");
    }

    async fn drag(&mut self, column: u16) {
        self.application
            .scroll_mouse(MouseEventKind::Drag(MouseButton::Left), column, 18);
        tokio::time::timeout(
            Duration::from_secs(5),
            self.application.wait_for_next_frame(),
        )
        .await
        .expect("dragging produces a frame");
    }
}

fn benchmark_conversation_redraw(criterion: &mut Criterion) {
    let runtime = tokio::runtime::Runtime::new().expect("the benchmark runtime starts");
    let mut group = criterion.benchmark_group("conversation_scroll");
    group
        .sample_size(10)
        .warm_up_time(Duration::from_secs(1))
        .measurement_time(Duration::from_secs(2));
    for (name, turns, recording) in [
        ("chat", 20, RecordedConversation::Chat),
        ("read", 5, RecordedConversation::Read),
        ("technical_debt", 1, RecordedConversation::TechnicalDebt),
        (
            "technical_debt_reads",
            1,
            RecordedConversation::TechnicalDebtReads,
        ),
    ] {
        let mut conversation = None;
        group.bench_with_input(BenchmarkId::new(name, turns), &turns, |benchmark, _| {
            let conversation = conversation
                .get_or_insert_with(|| runtime.block_on(Conversation::build(turns, recording)));
            benchmark.iter_custom(|iterations| {
                let started = Instant::now();
                runtime.block_on(async {
                    for _ in 0..iterations {
                        conversation.scroll().await;
                    }
                });
                started.elapsed()
            });
        });
    }
    group.finish();
    let mut group = criterion.benchmark_group("technical_debt_selection_drag");
    group
        .sample_size(10)
        .warm_up_time(Duration::from_secs(1))
        .measurement_time(Duration::from_secs(2));
    let mut conversation = None;
    let mut column = 100;
    group.bench_function("drag", |benchmark| {
        let conversation = conversation.get_or_insert_with(|| {
            let mut conversation = runtime.block_on(Conversation::build(
                1,
                RecordedConversation::TechnicalDebtReads,
            ));
            conversation
                .application
                .scroll_mouse(MouseEventKind::Down(MouseButton::Left), 0, 1);
            runtime.block_on(conversation.application.wait_for_next_frame());
            conversation
        });
        benchmark.iter_custom(|iterations| {
            let started = Instant::now();
            runtime.block_on(async {
                for _ in 0..iterations {
                    conversation.drag(column).await;
                    column = if column == 100 { 90 } else { 100 };
                }
            });
            started.elapsed()
        });
    });
    group.finish();
}

fn measure_session_restore(home: &Path) {
    let runtime = tokio::runtime::Runtime::new().expect("the benchmark runtime starts");
    let started = Instant::now();
    let application = runtime.enter();
    let mut restored = support::build_test_app(home)
        .with_arguments(&["--session", "0"])
        .run();
    drop(application);
    let screen = runtime.block_on(restored.wait_for_next_frame());
    let elapsed = started.elapsed();
    let screen = read_screen(&screen);
    assert!(
        screen.contains("Definition of done"),
        "the restored response appears in the first frame: {screen}"
    );
    println!("{}", elapsed.as_nanos());
}

fn prepare_saved_session() -> tempfile::TempDir {
    let home = tempfile::tempdir().expect("the benchmark home can be created");
    let credentials = json!({"type":"oauth", "access":"recorded-access", "refresh":"recorded-refresh", "expires":4_102_444_800_000_u64, "clientId":"recorded-client", "scopes":["chatgpt.tokens.use.direct"]});
    let contents = include_str!("fixtures/technical_debt/session.jsonl");
    support::build_app_snapshot(home.path())
        .build_configuration(json!({"default_provider": "openai", "providers": {"openai": {"address": "http://127.0.0.1:1", "default_model": "model", "models": [{"name": "model"}]}}}))
        .build_file(".shodan/openai.json", credentials.to_string())
        .build_file(support::get_project_session_path("26-01-01_00-00-00-000.jsonl"), contents)
        .write()
        .expect("the benchmark snapshot can be written");
    let read_results = contents
        .lines()
        .map(|line| {
            serde_json::from_str::<serde_json::Value>(line).expect("the session record is valid")
        })
        .filter(|record| {
            record["tool_result"]["result"]["Ok"]["presentation"]["ReadText"].is_object()
        })
        .count();
    assert!(
        read_results >= 5,
        "the session contains representative file reads: {read_results}"
    );
    eprintln!(
        "restore workload: {} bytes, {read_results} file reads",
        contents.len()
    );
    home
}

fn benchmark_session_restore(criterion: &mut Criterion) {
    let home = std::sync::OnceLock::new();
    let mut group = criterion.benchmark_group("session_restore");
    group
        .sample_size(10)
        .warm_up_time(Duration::from_secs(1))
        .measurement_time(Duration::from_secs(2));
    group.bench_function("cold_process", |benchmark| {
        let home = home.get_or_init(prepare_saved_session);
        benchmark.iter_custom(|iterations| {
            let mut elapsed = Duration::ZERO;
            for _ in 0..iterations {
                let output = std::process::Command::new(
                    std::env::current_exe().expect("the benchmark executable exists"),
                )
                .env("SHODAN_RESTORE_BENCHMARK_HOME", home.path())
                .output()
                .expect("the restore worker starts");
                assert!(
                    output.status.success(),
                    "restore worker failed: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                let nanoseconds: u64 = std::str::from_utf8(&output.stdout)
                    .expect("the worker output is text")
                    .trim()
                    .parse()
                    .expect("the worker reports elapsed nanoseconds");
                elapsed += Duration::from_nanos(nanoseconds);
            }
            elapsed
        });
    });
    group.finish();
}

criterion_group!(
    benches,
    benchmark_conversation_redraw,
    benchmark_session_restore
);

fn main() {
    if let Some(home) = std::env::var_os("SHODAN_RESTORE_BENCHMARK_HOME") {
        measure_session_restore(Path::new(&home));
    } else {
        benches();
        Criterion::default().configure_from_args().final_summary();
    }
}
