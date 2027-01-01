use whio_platform::jobs::RunnerBuilder;

pub(crate) type KindRegistration = fn(RunnerBuilder) -> RunnerBuilder;

#[derive(Debug)]
pub(crate) struct QueueRegistration {
    pub(crate) name: &'static str,
    pub(crate) kinds: &'static [KindRegistration],
}

pub(crate) fn queues() -> Vec<QueueRegistration> {
    vec![
        QueueRegistration {
            name: whio_metadata::jobs::METADATA_REFRESH_QUEUE,
            kinds: &[whio_metadata::jobs::handler::register],
        },
        QueueRegistration {
            name: whio_listens::jobs::LISTEN_DELIVERY_QUEUE,
            kinds: &[whio_listens::jobs::handler::register],
        },
        QueueRegistration {
            name: whio_acquisition::jobs::ACQUISITION_QUEUE,
            kinds: &[whio_acquisition::jobs::handler::register],
        },
        QueueRegistration {
            name: whio_playlists::jobs::PLAYLISTS_QUEUE,
            kinds: &[whio_playlists::jobs::handler::register],
        },
    ]
}
