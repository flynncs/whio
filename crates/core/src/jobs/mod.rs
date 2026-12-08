pub mod acquisition;
pub mod listening_delivery;
pub mod metadata_refresh;
pub mod playlists;
pub mod probe;
mod retry;

use awa::{ClientBuilder, QueueConfig};

pub(crate) use retry::RetryPolicy;
pub(crate) type KindRegistration = fn(ClientBuilder, RetryPolicy) -> ClientBuilder;

#[derive(Debug)]
pub(crate) struct QueueRegistration {
    pub(crate) name: &'static str,
    pub(crate) kinds: &'static [KindRegistration],
}

pub(crate) fn queues() -> Vec<QueueRegistration> {
    vec![
        QueueRegistration {
            name: probe::PROBE_QUEUE,
            kinds: &[probe::register],
        },
        QueueRegistration {
            name: crate::features::metadata::jobs::METADATA_REFRESH_QUEUE,
            kinds: &[metadata_refresh::register],
        },
        QueueRegistration {
            name: crate::features::music_library::delivery_jobs::LISTEN_DELIVERY_QUEUE,
            kinds: &[listening_delivery::register],
        },
        QueueRegistration {
            name: crate::features::acquisition::jobs::ACQUISITION_QUEUE,
            kinds: &[acquisition::register],
        },
        QueueRegistration {
            name: crate::features::music_library::playlists::jobs::PLAYLISTS_QUEUE,
            kinds: &[playlists::register],
        },
    ]
}

pub(crate) fn register(
    builder: ClientBuilder,
    queues: &[&QueueRegistration],
    config: &QueueConfig,
    retry_policy: RetryPolicy,
) -> ClientBuilder {
    queues.iter().fold(builder, |builder, queue| {
        queue.kinds.iter().fold(
            builder.queue(queue.name, config.clone()),
            |builder, kind| kind(builder, retry_policy),
        )
    })
}
