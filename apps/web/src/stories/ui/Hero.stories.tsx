import type { Meta, StoryObj } from '@storybook/react-vite'
import { Ellipsis, Heart, Play, Shuffle } from 'lucide-react'
import { Artwork, Mosaic } from '@/components/ui/artwork'
import { Button } from '@/components/ui/button'
import { Fact, FactLabel, FactValue, Facts } from '@/components/ui/facts'
import { Hero, HeroActions, HeroArt, HeroByline, HeroContent, HeroEyebrow, HeroTitle } from '@/components/ui/hero'
import { Link } from '@/components/ui/link'
import { Pane } from '@/components/ui/pane'
import { AlbumTheme } from '@/components/ui/player'
import { cover, moss } from '../../mocks/data'
import { BothDensities } from '../kit'

const meta = {
  title: 'Components/Hero',
  component: Hero,
  tags: ['autodocs'],
  parameters: {
    docs: {
      description: {
        component: `
the header of an album, playlist or artist: art, eyebrow, title, byline, actions and facts. it sits in a \`Pane surface="wash"\` inside an \`AlbumTheme\`, so the eyebrow and the play button take the album's colour.
on touch it centres, the title drops to h2, text buttons share the width and the facts hide.`,
      },
    },
  },
} satisfies Meta<typeof Hero>
export default meta
type Story = StoryObj<typeof meta>

const facts = [['tracks', '11'], ['length', '48 min'], ['format', 'flac 24/96'], ['plays', '1,204']]

export const Album: Story = {
  render: () => (
    <AlbumTheme accent={moss.accent} wash={moss.wash}>
      <BothDensities>
        <Pane surface="wash">
          <Hero>
            <HeroArt><Artwork src={cover(3)} size={200} lift alt="Cover of Mossbank" /></HeroArt>
            <HeroContent>
              <HeroEyebrow>album · 2024</HeroEyebrow>
              <HeroTitle>Mossbank</HeroTitle>
              <HeroByline><Artwork src={cover(5)} size={24} shape="round" /><Link href="#">Pōkeka</Link></HeroByline>
              <HeroActions>
                <Button variant="primary"><Play />Play</Button>
                <Button><Shuffle />Shuffle</Button>
                <Button size="icon" variant="ghost" aria-label="Love"><Heart /></Button>
                <Button size="icon" variant="ghost" aria-label="More"><Ellipsis /></Button>
              </HeroActions>
            </HeroContent>
            <Facts>{facts.map(([k, v]) => <Fact key={k}><FactLabel>{k}</FactLabel><FactValue>{v}</FactValue></Fact>)}</Facts>
          </Hero>
        </Pane>
      </BothDensities>
    </AlbumTheme>
  ),
}

export const Playlist: Story = {
  render: () => (
    <Pane>
      <Hero>
        <HeroArt><Mosaic srcs={[cover(1), cover(2), cover(7), cover(8)]} className="size-50" /></HeroArt>
        <HeroContent>
          <HeroEyebrow>playlist · 64 tracks</HeroEyebrow>
          <HeroTitle>Late drives</HeroTitle>
          <HeroActions><Button variant="primary"><Play />Play</Button><Button>Edit</Button></HeroActions>
        </HeroContent>
      </Hero>
    </Pane>
  ),
}
