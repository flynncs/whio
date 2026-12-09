// shared bits for screen stories: shell parts and the desktop/phone story pair.
import type { ReactNode } from 'react'
import type { StoryObj } from '@storybook/react-vite'
import { AlbumTheme, MiniPlayer, Sidebar, StatusBar, type NavGroup } from '@ui'
import { moss, playing } from '../../mocks/data'

export type Density = 'desktop' | 'touch'
export interface ScreenArgs { density: Density }

export const side = (groups: NavGroup[], current: string, mini = true) => (
  <Sidebar groups={groups} current={current} user={{ name: 'flynn', role: 'admin' }}
    footer={mini ? <AlbumTheme theme={moss}><MiniPlayer track={playing.track} state={playing.state} place="sidebar" /></AlbumTheme> : undefined} />
)
export const dock = <AlbumTheme theme={moss}><MiniPlayer track={playing.track} state={playing.state} /></AlbumTheme>
export const status = (left: ReactNode) => <StatusBar keys={[['/', 'search'], ['space', 'play'], ['l', 'love'], ['?', 'keys']]}>{left}</StatusBar>

/** story pair: desktop at 1440×900, phone at 390×844 with touch density. */
export const desktop: StoryObj<ScreenArgs> = { args: { density: 'desktop' }, globals: { viewport: { value: 'desktop', isRotated: false } } }
export const phone: StoryObj<ScreenArgs> = { args: { density: 'touch' }, globals: { viewport: { value: 'phone', isRotated: false } } }
