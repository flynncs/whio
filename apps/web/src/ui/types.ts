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
export interface AlbumTheme { accent: string; wash: string }
export interface LyricLine { at: string; text: string }
