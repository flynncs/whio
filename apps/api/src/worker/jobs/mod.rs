use whio::platform::jobs::RunnerBuilder;

pub(crate) type KindRegistration = fn(RunnerBuilder) -> RunnerBuilder;

#[derive(Debug)]
pub(crate) struct QueueRegistration {
    pub(crate) name: &'static str,
    pub(crate) kinds: &'static [KindRegistration],
}

pub(crate) fn queues() -> Vec<QueueRegistration> {
    vec![
        QueueRegistration {
            name: whio::metadata::jobs::METADATA_REFRESH_QUEUE,
            kinds: &[whio::metadata::jobs::handler::register],
        },
        QueueRegistration {
            name: whio::listens::jobs::LISTEN_DELIVERY_QUEUE,
            kinds: &[whio::listens::jobs::handler::register],
        },
        QueueRegistration {
            name: whio::acquisition::jobs::ACQUISITION_QUEUE,
            kinds: &[whio::acquisition::jobs::handler::register],
        },
        QueueRegistration {
            name: whio::playlists::jobs::PLAYLISTS_QUEUE,
            kinds: &[whio::playlists::jobs::handler::register],
        },
    ]
}
