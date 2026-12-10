// view models the ui renders. features map api responses into these.
export interface TrackView {
  id: string
  title: string
  artist: string
  album?: string
  featuring?: string
  duration: string
  plays?: number
  loved?: boolean
  cover?: string
  /** why it can't play right now, e.g. "not on disk · resolving" */
  unavailable?: string
  source?: 'disk' | 'online'
}

export interface LyricLine { at: string; text: string }

/** an album, artist or mix tile. */
export interface TileView {
  id: string
  title: string
  sub?: string
  cover?: string
  href: string
  /** artists and people */
  round?: boolean
}

/** a row in a short list: recently added, history, artists. */
export interface RowView {
  id: string
  title: string
  sub?: string
  cover?: string
  href?: string
  /** right aligned, in mono: "3d", "40×", "8:14 pm" */
  meta?: string
  round?: boolean
}
