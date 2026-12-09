import type { Meta, StoryObj } from '@storybook/react-vite'
import { Button, SearchField, TextField } from '@ui'
import { BothDensities, Spec, Stack } from '../kit'

const meta = {
  title: 'Primitives/TextField',
  component: TextField,
  tags: ['autodocs'],
  args: { label: 'Name', placeholder: 'Symfonium · phone' },
  parameters: {
    docs: {
      description: {
        component: `
**use for** any typed input. label above, hint or error below. \`mono\` for urls, paths, tokens and ids.

\`SearchField\` is the search box: \`shortcut\` shows the key that focuses it, \`scope\` names what it searches. \`size="lg"\` only on the search page.

**don't** use placeholder as the label.`,
      },
    },
  },
} satisfies Meta<typeof TextField>
export default meta
type Story = StoryObj<typeof meta>

export const Playground: Story = {}

export const States: Story = {
  render: () => (
    <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, 320px)', gap: 24 }}>
      <TextField label="Name" hint="shown in your session list" defaultValue="Symfonium · phone" />
      <TextField label="Server url" mono defaultValue="https://music.example.nz" />
      <TextField label="Api key" mono error="401 from last.fm, the key was rejected" defaultValue="3f9a…c21e" />
      <TextField label="Library path" mono isDisabled defaultValue="/music" />
    </div>
  ),
}

export const Search: Story = {
  render: () => (
    <Stack>
      <Spec title="md, in a toolbar"><SearchField aria-label="Search library" placeholder="Search library" shortcut="/" /><Button>Filter</Button></Spec>
      <Spec title="lg, search page"><div style={{ width: 560 }}><SearchField aria-label="Search" size="lg" scope="everything" placeholder="Artists, albums, tracks" /></div></Spec>
    </Stack>
  ),
}

export const Touch: Story = {
  render: () => (
    <BothDensities>
      <div style={{ display: 'flex', flexDirection: 'column', gap: 16, padding: 12 }}>
        <SearchField aria-label="Search" placeholder="Search" />
        <TextField label="Name" defaultValue="Kitchen speaker" />
      </div>
    </BothDensities>
  ),
}
