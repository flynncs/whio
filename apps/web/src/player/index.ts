// the audio player. one per tab, outside react: components read it with usePlayer and call the actions.
export * as player from './engine'
export { usePlayer, currentTrack, type PlayerState, type Repeat } from './store'
