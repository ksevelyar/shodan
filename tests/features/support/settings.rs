use serde_json::Value;

pub struct TestHome {
    path: std::path::PathBuf,
}

impl TestHome {
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl Drop for TestHome {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.path).expect("the temporary home can be removed");
    }
}

pub fn create_home(configuration: Value) -> TestHome {
    let Value::Object(configuration) = configuration else {
        panic!("the provider configuration must be an object");
    };
    let path = std::env::temp_dir().join(format!("shodan-home-{}", uuid::Uuid::new_v4()));
    let directory = path.join(".shodan");
    std::fs::create_dir_all(&directory).expect("the configuration directory can be created");
    let file = std::fs::File::create(directory.join("settings.json"))
        .expect("the configuration file can be created");
    serde_json::to_writer(file, &configuration).expect("the configuration can be written");
    TestHome { path }
}

pub fn create_openai_home(address: &str) -> TestHome {
    let home = create_home(serde_json::json!({
        "default_provider": "openai",
        "providers": {"openai": {
            "address": address,
            "authentication_address": address,
            "default_model": "gpt-6.1-terra",
            "models": [{"name": "gpt-6.1-terra", "thinking_level": "high"}, {"name": "gpt-6-luna", "thinking_level": "max"}]
        }}
    }));
    std::fs::write(
        home.path().join(".shodan/openai.json"),
        serde_json::json!({
            "type": "oauth", "access": "recorded-access", "refresh": "recorded-refresh",
            "expires": 4_102_444_800_000_u64, "clientId": "recorded-client",
            "scopes": ["chatgpt.tokens.use.direct"]
        })
        .to_string(),
    )
    .expect("the credentials can be written");
    home
}

use std::time::Duration;
use tokio::{net::TcpListener, time::timeout};

pub static LOGIN_PORT: LoginPort = LoginPort(tokio::sync::Mutex::const_new(()));

pub struct LoginPort(tokio::sync::Mutex<()>);

impl LoginPort {
    pub async fn lock(&self) -> tokio::sync::MutexGuard<'_, ()> {
        let guard = self.0.lock().await;
        let port_timeout = Duration::from_secs(5);
        timeout(port_timeout, async {
            loop {
                if TcpListener::bind("127.0.0.1:1455").await.is_ok() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the login callback port becomes available");
        guard
    }
}

pub async fn wait_for_session_unlock(home_directory: &std::path::Path) {
    let working_directory = std::env::current_dir().expect("the working directory exists");
    let directory = home_directory.join(".shodan/sessions").join(
        working_directory
            .strip_prefix("/")
            .expect("the working directory is absolute"),
    );
    let timeout = Duration::from_secs(5);
    tokio::time::timeout(timeout, async {
        loop {
            let unlocked = std::fs::read_dir(&directory)
                .expect("the session directory exists")
                .filter_map(Result::ok)
                .filter(|entry| {
                    entry
                        .path()
                        .extension()
                        .is_some_and(|extension| extension == "lock")
                })
                .all(|entry| {
                    let file = std::fs::OpenOptions::new()
                        .read(true)
                        .write(true)
                        .open(entry.path())
                        .expect("the session lock exists");
                    file.try_lock().is_ok()
                });
            if unlocked {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the session locks are released");
}
