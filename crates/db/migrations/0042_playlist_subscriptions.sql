CREATE TABLE user_playlist_subscriptions (
    user_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    playlist_id UUID NOT NULL REFERENCES managed_playlists (playlist_id) ON DELETE CASCADE,
    subscribed_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (user_id, playlist_id)
);

CREATE INDEX user_playlist_subscriptions_playlist_idx
    ON user_playlist_subscriptions (playlist_id);
