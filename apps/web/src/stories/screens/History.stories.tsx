import type { Meta } from '@storybook/react-vite'
import { HistoryView } from '@features/listen'
import { historyDays } from '../../mocks/data'
import { ListenFrame, desktop, phone, type ScreenArgs } from '../frame'

function History({ density }: ScreenArgs) {
  return (
    <ListenFrame density={density} current="history" tab="library" title="History">
      <HistoryView total={18342} days={historyDays} more onMore={() => {}} />
    </ListenFrame>
  )
}

const meta = { title: 'Screens/Listener/History', component: History, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof History>
export default meta
export const Desktop = { ...desktop }
export const Phone = { ...phone }
