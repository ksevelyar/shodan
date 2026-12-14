use tokio::time::Instant;

#[derive(Clone)]
pub(crate) enum Clock {
    Real,
    #[cfg(feature = "behavioural-tests")]
    Simulated(tokio::sync::watch::Receiver<Instant>),
}

impl Clock {
    pub(crate) fn now(&self) -> Instant {
        match self {
            Self::Real => Instant::now(),
            #[cfg(feature = "behavioural-tests")]
            Self::Simulated(time) => *time.borrow(),
        }
    }

    pub(crate) async fn timeout_at<F: std::future::Future>(
        &self,
        deadline: Instant,
        future: F,
    ) -> Option<F::Output> {
        match self {
            Self::Real => tokio::time::timeout_at(deadline, future).await.ok(),
            #[cfg(feature = "behavioural-tests")]
            Self::Simulated(_) => {
                tokio::select! {
                    biased;
                    result = future => Some(result),
                    () = self.sleep_until(deadline) => None,
                }
            }
        }
    }

    pub(crate) async fn sleep_until(&self, deadline: Instant) {
        match self {
            Self::Real => tokio::time::sleep_until(deadline).await,
            #[cfg(feature = "behavioural-tests")]
            Self::Simulated(time) => {
                let mut time = time.clone();
                loop {
                    if *time.borrow_and_update() >= deadline {
                        return;
                    }
                    time.changed()
                        .await
                        .expect("the simulated clock remains available");
                }
            }
        }
    }
}

pub(crate) async fn build_clock() -> Result<Clock, std::io::Error> {
    #[cfg(feature = "behavioural-tests")]
    if let Some(address) = std::env::var_os("SHODAN_TEST_CLOCK") {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let mut connection =
            tokio::net::TcpStream::connect(address.to_string_lossy().as_ref()).await?;
        let (sender, receiver) = tokio::sync::watch::channel(Instant::now());
        tokio::spawn(async move {
            while let Ok(nanoseconds) = connection.read_u64().await {
                let duration = std::time::Duration::from_nanos(nanoseconds);
                sender.send_modify(|time| *time += duration);
                if connection.write_u8(1).await.is_err() {
                    break;
                }
            }
        });
        return Ok(Clock::Simulated(receiver));
    }
    Ok(Clock::Real)
}
