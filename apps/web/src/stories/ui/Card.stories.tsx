import type { Meta, StoryObj } from '@storybook/react-vite'
import { Play } from 'lucide-react'
import { Artwork } from '@/components/ui/artwork'
import { Card, CardDescription, CardGrid, CardMedia, CardPlay, CardTitle } from '@/components/ui/card'
import { Link } from '@/components/ui/link'
import { cover } from '../../mocks/data'
import { BothDensities } from '../kit'

const meta = {
  title: 'Components/Card',
  component: Card,
  tags: ['autodocs'],
  parameters: {
    docs: {
      description: {
        component: `
\`\`\`tsx
<CardGrid>
  <Card>
    <CardMedia>
      <Link href="/album/1" aria-label="Mossbank"><Artwork src={…} size="fill" /></Link>
      <CardPlay aria-label="Play Mossbank"><Play /></CardPlay>
    </CardMedia>
    <CardTitle><Link href="/album/1">Mossbank</Link></CardTitle>
    <CardDescription>Pōkeka</CardDescription>
  </Card>
</CardGrid>
\`\`\`

an album, playlist or mix tile. hovering shows the play button. \`CardGrid\` is five across on desktop (change it with \`grid-cols-*\`) and a sideways row on touch: use it for shelves. \`layout="wrap"\` fills the width and wraps, two across on touch: use it for a whole library.`,
      },
    },
  },
} satisfies Meta<typeof Card>
export default meta
type Story = StoryObj<typeof meta>

const albums = [['Mossbank', 'Pōkeka'], ['Kaitiaki', 'Tarn & Scree'], ['Hui', 'Ana Kerei'], ['Ridge', 'Low Saddle'], ['Kahu', 'Pōkeka']]

export const Grid: Story = {
  render: () => (
    <BothDensities>
      <CardGrid>
        {albums.map(([t, a], i) => (
          <Card key={t}>
            <CardMedia>
              <Link href="#" aria-label={t}><Artwork src={cover(i + 1)} size="fill" /></Link>
              <CardPlay aria-label={`Play ${t}`}><Play /></CardPlay>
            </CardMedia>
            <CardTitle><Link href="#">{t}</Link></CardTitle>
            <CardDescription>{a}</CardDescription>
          </Card>
        ))}
      </CardGrid>
    </BothDensities>
  ),
}

export const Wrap: Story = {
  render: () => (
    <BothDensities>
      <CardGrid layout="wrap">
        {[...albums, ...albums].map(([t, a], i) => (
          <Card key={`${t}${i}`}>
            <CardMedia>
              <Link href="#" aria-label={t}><Artwork src={cover((i % 8) + 1)} size="fill" /></Link>
              <CardPlay aria-label={`Play ${t}`}><Play /></CardPlay>
            </CardMedia>
            <CardTitle><Link href="#">{t}</Link></CardTitle>
            <CardDescription>{a}</CardDescription>
          </Card>
        ))}
      </CardGrid>
    </BothDensities>
  ),
}
