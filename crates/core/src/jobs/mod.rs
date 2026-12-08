pub mod probe;

use awa::{ClientBuilder, QueueConfig};

pub(crate) use whio_platform::jobs::RetryPolicy;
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
            kinds: &[crate::features::metadata::jobs::handler::register],
        },
        QueueRegistration {
            name: crate::features::listens::jobs::LISTEN_DELIVERY_QUEUE,
            kinds: &[crate::features::listens::jobs::handler::register],
        },
        QueueRegistration {
            name: crate::features::acquisition::jobs::ACQUISITION_QUEUE,
            kinds: &[crate::features::acquisition::jobs::handler::register],
        },
        QueueRegistration {
            name: crate::features::playlists::jobs::PLAYLISTS_QUEUE,
            kinds: &[crate::features::playlists::jobs::handler::register],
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
