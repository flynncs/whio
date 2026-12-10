import type { ComponentProps } from 'react'
import { Slider as AriaSlider, SliderOutput as AriaSliderOutput, SliderThumb, SliderTrack as AriaSliderTrack, type SliderOutputProps, type SliderProps } from 'react-aria-components'
import { cn } from '@/lib/utils'

/**
 * seek, volume and settings. players give it an aria-label; forms compose a Label.
 *
 * <Slider defaultValue={30}>
 *   <Label>Discovery</Label>
 *   <SliderTrack />
 *   <SliderMarks><span>what you know</span><span>all new</span></SliderMarks>
 * </Slider>
 *
 * data-tone="neutral" for volume.
 */
export function Slider<T extends number | number[]>({ className, ...props }: SliderProps<T> & { 'data-tone'?: 'accent' | 'neutral' }) {
  return <AriaSlider data-slot="slider" className={cn('group/slider flex min-w-0 flex-col gap-1.5', className as string)} {...props} />
}

export function SliderTrack({ className }: { className?: string }) {
  return (
    <AriaSliderTrack data-slot="slider-track" className={cn('relative flex h-4 items-center before:absolute before:inset-x-0 before:h-0.5 before:bg-line touch:h-7 touch:before:h-0.75', className)}>
      {({ state }) => (
        <>
          <span className="absolute left-0 h-0.5 bg-acc group-data-[tone=neutral]/slider:bg-fg1 touch:h-0.75" style={{ width: `${state.getThumbPercent(0) * 100}%` }} />
          <SliderThumb className="top-1/2 h-2 w-0.5 bg-fg0 outline-none hovered:h-3 hovered:w-1 dragging:h-3 dragging:w-1 focus-visible:ring-1 focus-visible:ring-brand touch:h-2.75 touch:w-0.75" />
        </>
      )}
    </AriaSliderTrack>
  )
}

export function SliderOutput({ className, ...props }: SliderOutputProps) {
  return <AriaSliderOutput data-slot="slider-output" className={cn('font-mono text-num text-fg3', className as string)} {...props} />
}

/** labels under the track, spread end to end: two or three spans. */
export function SliderMarks({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="slider-marks" className={cn('flex items-center justify-between font-mono text-cap text-fg3', className)} {...props} />
}
