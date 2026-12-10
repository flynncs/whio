import type { Meta, StoryObj } from '@storybook/react-vite'
import { Label } from '@/components/ui/field'
import { Progress, ProgressHeader, ProgressTrack, ProgressValue } from '@/components/ui/progress'
import { Slider, SliderMarks, SliderOutput, SliderTrack } from '@/components/ui/slider'
import { Spec, Stack } from '../kit'

const meta = {
  title: 'Components/Progress',
  component: Progress,
  tags: ['autodocs'],
  parameters: {
    docs: {
      description: {
        component: `
\`\`\`tsx
<Progress value={62}>
  <ProgressHeader><Label>Kaitiaki</Label><ProgressValue /></ProgressHeader>
  <ProgressTrack />
</Progress>
\`\`\`

a 2px line for work in progress: downloads, scans, disk use. \`data-tone\` recolours it.
\`Slider\` is the same line with a thumb, for seek, volume and settings.`,
      },
    },
  },
} satisfies Meta<typeof Progress>
export default meta
type Story = StoryObj<typeof meta>

export const Bars: Story = {
  render: () => (
    <Stack className="w-90">
      <Progress value={62}><ProgressHeader><Label>Kaitiaki</Label><ProgressValue /></ProgressHeader><ProgressTrack /></Progress>
      <Progress value={30} data-tone="bad"><ProgressHeader><Label>Night rivers</Label><ProgressValue>403 · retry in 4m</ProgressValue></ProgressHeader><ProgressTrack /></Progress>
      <Progress value={91} data-tone="neutral"><ProgressHeader><Label>/music</Label><ProgressValue>1.8 of 2 TB</ProgressValue></ProgressHeader><ProgressTrack /></Progress>
      <Progress value={100} data-tone="ok" aria-label="Done" />
    </Stack>
  ),
}

export const Sliders: Story = {
  render: () => (
    <Stack className="w-90">
      <Spec title="setting">
        <Slider defaultValue={30} className="w-full">
          <div className="flex justify-between"><Label>Discovery</Label><SliderOutput /></div>
          <SliderTrack />
          <SliderMarks><span>what you know</span><span>all new</span></SliderMarks>
        </Slider>
      </Spec>
      <Spec title="volume">
        <Slider aria-label="Volume" defaultValue={70} data-tone="neutral" className="w-full"><SliderTrack /></Slider>
      </Spec>
    </Stack>
  ),
}
