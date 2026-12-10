import type { Meta } from '@storybook/react-vite'
import { QueueView } from '@features/player'
import { lateDrives } from '../../mocks/data'
import { ListenFrame, desktop, phone, type ScreenArgs } from '../frame'

function Queue({ density }: ScreenArgs) {
  return (
    <ListenFrame density={density} current="queue" tab="library" title="Queue">
      <QueueView tracks={lateDrives.slice(0, 8)} current={1} onMove={() => {}} onRemove={() => {}} onClear={() => {}} />
    </ListenFrame>
  )
}

function Empty({ density }: ScreenArgs) {
  return (
    <ListenFrame density={density} current="queue" tab="library" title="Queue">
      <QueueView tracks={[]} current={0} />
    </ListenFrame>
  )
}

const meta = { title: 'Screens/Listener/Queue', component: Queue, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof Queue>
export default meta
export const Desktop = { ...desktop }
export const Phone = { ...phone }
export const Nothing = { ...desktop, render: Empty }
