#[path = "../tests/features/support.rs"]
pub mod support;

use std::{
    path::Path,
    time::{Duration, Instant},
};

use criterion::Criterion;
use crossterm::event::{KeyCode, MouseButton, MouseEventKind};
use ratatui::{buffer::Buffer, style::Color};
use support::{
    RecordedProvider, TestApplication, build_app_snapshot, build_test_app,
    get_project_session_path, is_mcp_status_hidden, read_bottom_line, read_history, read_screen,
    receive_request, send_response,
};

const LONG_CONVERSATION: &str =
    include_str!("../tests/features/fixtures/tui/long_conversation/session.jsonl");

async fn run_restored_history(home: &Path) -> TestApplication {
    let mut application = build_test_app(home)
        .with_arguments(&["--session", "0"])
        .run();
    let frame = application.wait_for_next_frame().await;
    let screen = read_screen(&frame);
    assert!(
        screen.contains("read src/tools/mcp.rs"),
        "the restored conversation appears in the first frame: {screen}"
    );
    application
}

fn prepare_history() -> tempfile::TempDir {
    let home = tempfile::tempdir().expect("the benchmark home can be created");
    build_app_snapshot(home.path())
        .build_openai("http://127.0.0.1:1")
        .build_file(
            get_project_session_path("26-01-01_00-00-00-000.jsonl"),
            LONG_CONVERSATION,
        )
        .write()
        .expect("the benchmark snapshot can be written");
    home
}

fn benchmark_scroll_history(criterion: &mut Criterion) {
    let runtime = tokio::runtime::Runtime::new().expect("the benchmark runtime starts");
    let mut history = None;
    let mut application = None;
    let mut scroll_up = true;
    criterion.bench_function("user_scrolls_restored_conversation", |benchmark| {
        let application = application.get_or_insert_with(|| {
            let history = history.get_or_insert_with(prepare_history);
            runtime.block_on(run_restored_history(history.path()))
        });
        benchmark.iter_custom(|iterations| {
            let started = Instant::now();
            runtime.block_on(async {
                for _ in 0..iterations {
                    let kind = if scroll_up {
                        scroll_up = false;
                        MouseEventKind::ScrollUp
                    } else {
                        scroll_up = true;
                        MouseEventKind::ScrollDown
                    };
                    application.scroll_mouse(kind, 10, 10);
                    tokio::time::timeout(Duration::from_secs(5), application.wait_for_next_frame())
                        .await
                        .expect("scrolling produces a frame");
                }
            });
            started.elapsed()
        });
    });
}

fn benchmark_drag_selection(criterion: &mut Criterion) {
    let runtime = tokio::runtime::Runtime::new().expect("the benchmark runtime starts");
    let mut history = None;
    let mut application = None;
    let mut column = 100;
    criterion.bench_function("user_selects_text_in_restored_conversation", |benchmark| {
        let application = application.get_or_insert_with(|| {
            let history = history.get_or_insert_with(prepare_history);
            let mut application = runtime.block_on(run_restored_history(history.path()));
            application.scroll_mouse(MouseEventKind::Down(MouseButton::Left), 0, 1);
            runtime.block_on(application.wait_for_next_frame());
            application
        });
        benchmark.iter_custom(|iterations| {
            let started = Instant::now();
            runtime.block_on(async {
                for _ in 0..iterations {
                    application.scroll_mouse(MouseEventKind::Drag(MouseButton::Left), column, 18);
                    column = if column == 100 { 90 } else { 100 };
                    tokio::time::timeout(Duration::from_secs(5), application.wait_for_next_frame())
                        .await
                        .expect("dragging produces a frame");
                }
            });
            started.elapsed()
        });
    });
}

fn contains_highlighted_code(screen: &Buffer) -> bool {
    screen
        .content()
        .chunks(usize::from(screen.area.width))
        .any(|row| {
            row.windows(3).any(|cells| {
                cells[0].symbol() == "f"
                    && cells[1].symbol() == "n"
                    && cells[2].symbol() == " "
                    && cells[0].fg == Color::Rgb(200, 78, 78)
                    && cells[1].fg == Color::Rgb(200, 78, 78)
                    && matches!(
                        cells[0].bg,
                        Color::Rgb(38, 34, 41) | Color::Rgb(30, 52, 39) | Color::Rgb(73, 30, 39)
                    )
            })
        })
}

fn benchmark_resize_history(criterion: &mut Criterion) {
    let runtime = tokio::runtime::Runtime::new().expect("the benchmark runtime starts");
    let mut home = None;
    let mut application = None;
    let mut width = 100;
    criterion.bench_function("user_resizes_long_restored_conversation", |benchmark| {
        let application = application.get_or_insert_with(|| {
            let home = home.get_or_insert_with(|| {
                let home = tempfile::tempdir().expect("the benchmark home can be created");
                build_app_snapshot(home.path())
                    .build_openai("http://127.0.0.1:1")
                    .build_file(
                        get_project_session_path("26-12-15_19-07-55-903.jsonl"),
                        include_str!("../tests/features/fixtures/tui/resize/session.jsonl"),
                    )
                    .write()
                    .expect("the benchmark snapshot can be written");
                home
            });
            runtime.block_on(async {
                let mut application = build_test_app(home.path())
                    .with_arguments(&["--session", "0"])
                    .with_terminal_size(120, 24)
                    .run();
                application
                    .wait_for_screen(|screen| {
                        screen.area.width == 120
                            && read_screen(screen).contains("history-navigation")
                    })
                    .await;
                let mut highlighted = false;
                for _ in 0..400 {
                    application.press_key(KeyCode::PageUp);
                    let screen = tokio::time::timeout(
                        Duration::from_secs(5),
                        application.wait_for_next_frame(),
                    )
                    .await
                    .expect("scrolling produces a frame");
                    if contains_highlighted_code(&screen) {
                        highlighted = true;
                        break;
                    }
                }
                assert!(
                    highlighted,
                    "the restored conversation contains highlighted code"
                );
                application
            })
        });
        benchmark.iter_custom(|iterations| {
            let started = Instant::now();
            runtime.block_on(async {
                for _ in 0..iterations {
                    application.resize_terminal(width, 24);
                    application
                        .wait_for_screen(|screen| {
                            screen.area.width == width
                                && screen.area.height == 24
                                && contains_highlighted_code(screen)
                        })
                        .await;
                    width = if width == 100 { 120 } else { 100 };
                }
            });
            started.elapsed()
        });
    });
}

fn benchmark_restore_history(criterion: &mut Criterion) {
    let mut history = None;
    criterion.bench_function("user_resumes_session", |benchmark| {
        let history = history.get_or_insert_with(prepare_history);
        benchmark.iter_custom(|iterations| {
            let mut elapsed = std::time::Duration::ZERO;
            for _ in 0..iterations {
                let output = std::process::Command::new(
                    std::env::current_exe().expect("the benchmark executable exists"),
                )
                .env("SHODAN_RESTORE_BENCHMARK_HOME", history.path())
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
                elapsed += std::time::Duration::from_nanos(nanoseconds);
            }
            elapsed
        });
    });
}

fn benchmark_send_message(criterion: &mut Criterion) {
    let runtime = tokio::runtime::Runtime::new().expect("the benchmark runtime starts");
    criterion.bench_function(
        "user_sends_message_in_long_restored_conversation",
        |benchmark| {
            benchmark.iter_custom(|iterations| {
                runtime.block_on(async {
                    let mut elapsed = Duration::ZERO;
                    for _ in 0..iterations {
                        let (address, mut provider) = RecordedProvider::build_openai()
                            .with_response(include_str!(
                                "../tests/features/fixtures/openai/chat.txt"
                            ))
                            .start_paused()
                            .await;
                        let home = tempfile::tempdir().expect("the benchmark home can be created");
                        build_app_snapshot(home.path())
                            .build_openai(&address)
                            .build_file(
                                get_project_session_path("26-01-01_00-00-00-000.jsonl"),
                                LONG_CONVERSATION,
                            )
                            .write()
                            .expect("the benchmark snapshot can be written");
                        let mut application = build_test_app(home.path())
                            .with_arguments(&["--session", "0"])
                            .run();
                        application
                            .wait_for_screen(|screen| {
                                is_mcp_status_hidden(screen)
                                    && read_bottom_line(screen).contains("gpt-6.1-terra")
                            })
                            .await;
                        let started = Instant::now();
                        application.send_message("Summarize the conversation.");
                        let mut request = receive_request(&mut provider).await;
                        send_response(&mut request).await;
                        application
                            .wait_for_screen(|screen| {
                                read_history(screen).contains("Hello, world!")
                            })
                            .await;
                        elapsed += started.elapsed();
                    }
                    elapsed
                })
            });
        },
    );
}

fn measure_restore_history(home: &Path) {
    let started = Instant::now();
    let runtime = tokio::runtime::Runtime::new().expect("the benchmark runtime starts");
    runtime.block_on(run_restored_history(home));
    println!("{}", started.elapsed().as_nanos());
}

fn main() {
    if let Some(home) = std::env::var_os("SHODAN_RESTORE_BENCHMARK_HOME") {
        measure_restore_history(Path::new(&home));
    } else {
        let mut criterion = Criterion::default().configure_from_args();
        benchmark_scroll_history(&mut criterion);
        benchmark_drag_selection(&mut criterion);
        benchmark_resize_history(&mut criterion);
        criterion.final_summary();
        let mut criterion = Criterion::default().sample_size(10).configure_from_args();
        benchmark_send_message(&mut criterion);
        benchmark_restore_history(&mut criterion);
        criterion.final_summary();
    }
}
