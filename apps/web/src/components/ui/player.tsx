import type { CSSProperties, ComponentProps } from 'react'
import { Button as AriaButton, type ButtonProps } from 'react-aria-components'
import { cn } from '@/lib/utils'
import { Button } from './button'

/**
 * sets the album accent (--acc, --wash) for everything inside. the colours are stored with the album, never computed here.
 * use it around the player, the album header and the playing row only.
 */
export function AlbumTheme({ accent, wash, className, style, ...props }: ComponentProps<'div'> & { accent?: string; wash?: string }) {
  const vars = { ...(accent && { '--acc': accent }), ...(wash && { '--wash': wash }), ...style } as CSSProperties
  return <div data-slot="album-theme" className={cn('contents', className)} style={vars} {...props} />
}

/** mm:ss */
export const formatTime = (s: number) => `${String(Math.floor(s / 60)).padStart(2, '0')}:${String(Math.floor(s % 60)).padStart(2, '0')}`

/**
 * the right pane's player.
 *
 * <NowPlaying>
 *   <Artwork src={...} size="fill" lift />
 *   <NowPlayingHeader>
 *     <NowPlayingTitle>Kererū</NowPlayingTitle>
 *     <NowPlayingArtist>Mossbank · Kererū</NowPlayingArtist>
 *     <Button size="icon-sm" variant="ghost" aria-label="Love">…</Button>
 *   </NowPlayingHeader>
 *   <Slider aria-label="Seek">…</Slider>
 *   <Transport>…</Transport>
 *   <NowPlayingVolume>…</NowPlayingVolume>
 *   <UpNext>…</UpNext>
 * </NowPlaying>
 */
export function NowPlaying({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="now-playing" className={cn('flex min-h-0 flex-col gap-3.5', className)} {...props} />
}

/** title and artist on the left, actions on the right. */
export function NowPlayingHeader({ className, children, ...props }: ComponentProps<'div'>) {
  return (
    <div
      data-slot="now-playing-header"
      className={cn('grid grid-cols-[minmax(0,1fr)_auto] items-start gap-x-3 [&>[data-slot=button]]:col-start-2 [&>[data-slot=button]]:row-span-2 [&>[data-slot=button]]:row-start-1', className)}
      {...props}
    >
      {children}
    </div>
  )
}

export function NowPlayingTitle({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="now-playing-title" className={cn('truncate text-[18px]/6 font-semibold text-fg0', className)} {...props} />
}

export function NowPlayingArtist({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="now-playing-artist" className={cn('truncate text-fg2', className)} {...props} />
}

/** volume icon, slider, output device. */
export function NowPlayingVolume({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="now-playing-volume" className={cn('flex items-center gap-2.5 text-fg2 [&>svg]:size-4 [&>[data-slot=slider]]:flex-1', className)} {...props} />
}

/**
 * shuffle, previous, play, next, repeat.
 *
 * <Transport>
 *   <TransportButton aria-label="Shuffle" data-on><Shuffle /></TransportButton>
 *   <TransportButton aria-label="Previous"><SkipBack /></TransportButton>
 *   <TransportPlay aria-label="Pause"><Pause /></TransportPlay>
 *   …
 * </Transport>
 */
export function Transport({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="transport" className={cn('flex items-center justify-between px-1', className)} {...props} />
}

/** set data-on when shuffle or repeat is active. */
export function TransportButton({ className, ...props }: ButtonProps & { 'data-on'?: boolean }) {
  return <Button variant="ghost" size="icon" className={cn('text-fg data-[on]:text-acc', className as string)} {...props} />
}

export function TransportPlay({ className, ...props }: ButtonProps) {
  return <Button variant="primary" className={cn('size-13 p-0 touch:size-18 [&_svg]:size-5 [&_svg]:fill-current', className as string)} {...props} />
}

/** the queue preview under the player. */
export function UpNext({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="up-next" className={cn('min-h-0 overflow-hidden border-t border-line pt-2.5 [&_[data-slot=item]]:min-h-0 [&_[data-slot=item]]:border-b-0 [&_[data-slot=item]]:px-0 [&_[data-slot=item]]:py-0.5', className)} {...props} />
}

export function UpNextHeader({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="up-next-header" className={cn('mb-0.5 flex items-center justify-between font-mono text-cap text-fg3 [&_a]:text-fg2', className)} {...props} />
}

/**
 * the compact player: in the sidebar when there's no right pane, above the tabs on touch.
 *
 * <MiniPlayer>
 *   <MiniPlayerOpen aria-label="Open player">
 *     <Artwork src={...} size={44} />
 *     <MiniPlayerText><MiniPlayerTitle>…</MiniPlayerTitle><MiniPlayerArtist>…</MiniPlayerArtist></MiniPlayerText>
 *   </MiniPlayerOpen>
 *   <Button size="icon" variant="ghost" aria-label="Pause"><Pause /></Button>
 *   <MiniPlayerProgress value={0.4} />
 * </MiniPlayer>
 *
 * variant="sidebar" for the quieter desktop form.
 */
export function MiniPlayer({ className, variant = 'dock', ...props }: ComponentProps<'div'> & { variant?: 'dock' | 'sidebar' }) {
  return (
    <div
      data-slot="mini-player"
      data-variant={variant}
      className={cn(
        'relative flex h-15 min-w-0 items-center gap-2.5 rounded-ui border border-line2 bg-s1 pr-1.5 pl-2',
        'data-[variant=sidebar]:h-16 data-[variant=sidebar]:border-line data-[variant=sidebar]:bg-transparent',
        className,
      )}
      {...props}
    />
  )
}

export function MiniPlayerOpen({ className, ...props }: ButtonProps) {
  return (
    <AriaButton
      data-slot="mini-player-open"
      className={cn('flex min-w-0 flex-1 cursor-default items-center gap-2.5 text-left outline-none focus-visible:ring-1 focus-visible:ring-brand', className as string)}
      {...props}
    />
  )
}

export function MiniPlayerText({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="mini-player-text" className={cn('flex min-w-0 flex-1 flex-col', className)} {...props} />
}

export function MiniPlayerTitle({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="mini-player-title" className={cn('truncate text-fg0', className)} {...props} />
}

export function MiniPlayerArtist({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="mini-player-artist" className={cn('truncate font-mono text-cap text-fg3', className)} {...props} />
}

/** the 2px line along the bottom edge. value is 0 to 1. */
export function MiniPlayerProgress({ value, className }: { value: number; className?: string }) {
  return (
    <span aria-hidden data-slot="mini-player-progress" className={cn('absolute inset-x-[-1px] bottom-[-1px] h-0.5 bg-line', className)}>
      <span className="absolute inset-y-0 left-0 bg-acc" style={{ width: `${Math.min(1, Math.max(0, value)) * 100}%` }} />
    </span>
  )
}

/**
 * synced lyrics. the current line is larger and fills with the accent as it's sung. press a line to seek.
 *
 * <Lyrics>
 *   <LyricLine state="past" onPress={…}>…</LyricLine>
 *   <LyricLine state="current"><LyricSung>Under the</LyricSung> kōwhai</LyricLine>
 *   <LyricGap />
 * </Lyrics>
 */
export function Lyrics({ className, ...props }: ComponentProps<'div'>) {
  return (
    <div
      data-slot="lyrics"
      aria-live="off"
      className={cn('flex flex-col items-start gap-3.5 overflow-hidden mask-[linear-gradient(180deg,transparent_0,#000_18%,#000_72%,transparent_100%)]', className)}
      {...props}
    />
  )
}

export function LyricLine({ className, state = 'next', ...props }: ButtonProps & { state?: 'past' | 'current' | 'next' }) {
  return (
    <AriaButton
      data-slot="lyric-line"
      data-state={state}
      aria-current={state === 'current' || undefined}
      className={cn(
        'cursor-default text-left text-[24px]/8.5 font-medium tracking-[-0.015em] text-fg2 outline-none focus-visible:ring-1 focus-visible:ring-brand',
        'data-[state=past]:text-fg3 data-[state=current]:text-[30px]/10 data-[state=current]:font-semibold data-[state=current]:text-fg0',
        'touch:text-[21px]/7 touch:data-[state=current]:text-[26px]/8',
        className as string,
      )}
      {...props}
    />
  )
}

export function LyricSung({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="lyric-sung" className={cn('text-acc', className)} {...props} />
}

/** an instrumental break: three dots. */
export function LyricGap({ className, ...props }: ComponentProps<'div'>) {
  return (
    <div data-slot="lyric-gap" aria-hidden className={cn('flex h-4.25 items-center gap-1.5 *:size-1.5 *:bg-fg3', className)} {...props}>
      <i /><i /><i />
    </div>
  )
}
