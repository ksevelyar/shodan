use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io,
    path::{Component, Path, PathBuf},
};

pub struct AppSnapshotBuilder {
    home: PathBuf,
    files: Vec<(PathBuf, Vec<u8>)>,
    configuration: Option<Value>,
    providers: BTreeMap<String, Value>,
    default_provider: Option<String>,
    conflicting_setup: bool,
}

pub fn get_project_session_path(name: &str) -> PathBuf {
    let project_directory = std::env::current_dir().expect("the project directory is available");
    Path::new(".shodan/sessions")
        .join(
            project_directory
                .strip_prefix("/")
                .expect("the project directory is absolute"),
        )
        .join(name)
}

pub fn build_app_snapshot(home: &Path) -> AppSnapshotBuilder {
    AppSnapshotBuilder {
        home: home.to_owned(),
        files: Vec::new(),
        configuration: None,
        providers: BTreeMap::new(),
        default_provider: None,
        conflicting_setup: false,
    }
}

impl AppSnapshotBuilder {
    pub fn build_file(mut self, path: impl Into<PathBuf>, contents: impl AsRef<[u8]>) -> Self {
        self.files.push((path.into(), contents.as_ref().to_vec()));
        self
    }

    pub fn build_configuration(mut self, configuration: Value) -> Self {
        self.conflicting_setup |= self.configuration.replace(configuration).is_some();
        self
    }

    pub fn build_llama(mut self, address: &str) -> Self {
        self.conflicting_setup |= self
            .providers
            .insert(
                "llama".to_owned(),
                json!({
                    "address": address, "default_model": "Inkling-2-Mini-UD-IQ3_XXS", "models": [{"name": "Inkling-2-Mini-UD-IQ3_XXS"}]
                }),
            )
            .is_some();
        self
    }

    pub fn build_openai(mut self, address: &str) -> Self {
        self.conflicting_setup |= self
            .providers
            .insert(
                "openai".to_owned(),
                json!({
                    "address": address, "authentication_address": address,
                    "default_model": "gpt-6.1-terra", "models": [
                        {"name": "gpt-6.1-terra", "thinking_level": "high"},
                        {"name": "gpt-6-luna", "thinking_level": "max"}
                    ]
                }),
            )
            .is_some();
        self.files.push((
            PathBuf::from(".shodan/openai/authentication.json"),
            json!({
                "type": "oauth", "access": "recorded-access", "refresh": "recorded-refresh",
                "expires": 4_102_444_800_000_u64, "clientId": "recorded-client",
                "scopes": ["chatgpt.tokens.use.direct"]
            })
            .to_string()
            .into_bytes(),
        ));
        self
    }

    pub fn build_openrouter(mut self, address: &str) -> Self {
        self.conflicting_setup |= self
            .providers
            .insert(
                "openrouter".to_owned(),
                json!({
                    "address": address, "default_model": "z-ai/glm-5.3-flash",
                    "models": [{"name": "z-ai/glm-5.3-flash"}]
                }),
            )
            .is_some();
        self
    }

    pub fn with_default_provider(mut self, name: &str) -> Self {
        self.conflicting_setup |= self.default_provider.replace(name.to_owned()).is_some();
        self
    }

    /// Writes the declared application snapshot into the test home.
    ///
    /// # Errors
    /// Returns an error when setup conflicts or a file cannot be written.
    pub fn write(mut self) -> io::Result<()> {
        if self.conflicting_setup {
            return Err(io::Error::other(
                "snapshot settings were specified more than once",
            ));
        }
        if self.configuration.is_some()
            && (!self.providers.is_empty() || self.default_provider.is_some())
        {
            return Err(io::Error::other(
                "custom configuration conflicts with provider setup",
            ));
        }
        let configuration = if let Some(configuration) = self.configuration {
            Some(configuration)
        } else if self.providers.is_empty() {
            if self.default_provider.is_some() {
                return Err(io::Error::other("default provider requires provider setup"));
            }
            None
        } else {
            let default = match self.default_provider {
                Some(default) if self.providers.contains_key(&default) => default,
                Some(_) => return Err(io::Error::other("default provider is not configured")),
                None if self.providers.len() == 1 => self
                    .providers
                    .keys()
                    .next()
                    .expect("provider exists")
                    .clone(),
                None => {
                    return Err(io::Error::other(
                        "multiple providers require a default provider",
                    ));
                }
            };
            Some(json!({"default_provider": default, "providers": self.providers}))
        };
        if let Some(configuration) = configuration {
            self.files.push((
                PathBuf::from(".shodan/settings.json"),
                configuration.to_string().into_bytes(),
            ));
        }
        let mut paths = std::collections::BTreeSet::new();
        for (path, _) in &self.files {
            if path.as_os_str().is_empty()
                || !path
                    .components()
                    .all(|component| matches!(component, Component::Normal(_)))
            {
                return Err(io::Error::other(
                    "snapshot paths must be relative to the test home",
                ));
            }
            if !paths.insert(path) {
                return Err(io::Error::other(format!(
                    "duplicate snapshot file: {}",
                    path.display()
                )));
            }
        }
        for (path, contents) in self.files {
            let path = self.home.join(path);
            std::fs::create_dir_all(path.parent().expect("snapshot file has a parent"))?;
            std::fs::write(path, contents)?;
        }
        Ok(())
    }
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
