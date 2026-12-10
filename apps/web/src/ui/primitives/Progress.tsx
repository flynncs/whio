import type { ReactNode } from 'react'
import { Label, ProgressBar, Slider as AriaSlider, SliderThumb, SliderTrack } from 'react-aria-components'
import './progress.css'

export type ProgressTone = 'accent' | 'ok' | 'bad' | 'neutral'

/**
 * 2px track. download progress, play counts, disk use.
 * `label` is always the accessible name; `showLabel` also prints it above the track.
 * `valueLabel` replaces the percentage (e.g. "403 · retry in 4m").
 */
export function Progress({ value, label, tone = 'accent', showLabel, showValue, valueLabel }: { value: number; label: string; tone?: ProgressTone; showLabel?: boolean; showValue?: boolean; valueLabel?: string }) {
  return (
    <ProgressBar className="w-progress" value={value} aria-label={label} data-tone={tone} data-labelled={showLabel || undefined}>
      {({ percentage }) => {
        const v = (showValue || valueLabel) && <span className="w-num">{valueLabel ?? `${Math.round(percentage ?? 0)}%`}</span>
        const track = <span className="w-track"><span className="fill" style={{ width: `${percentage}%` }} /></span>
        return showLabel ? (
          <>
            <span className="head"><span className="lbl w-ell">{label}</span>{v}</span>
            {track}
          </>
        ) : <>{track}{v}</>
      }}
    </ProgressBar>
  )
}

/** seek, volume and settings. `showLabel` prints the label above, for forms; players keep it hidden. */
export function Slider({ label, showLabel, value, defaultValue, maxValue = 100, onChange, tone = 'accent', start, middle, end }: {
  label: string
  showLabel?: boolean
  value?: number
  defaultValue?: number
  maxValue?: number
  onChange?: (v: number) => void
  tone?: 'accent' | 'neutral'
  start?: ReactNode
  middle?: ReactNode
  end?: ReactNode
}) {
  return (
    <AriaSlider className="w-slider" aria-label={showLabel ? undefined : label} value={value} defaultValue={defaultValue} maxValue={maxValue} onChange={onChange} data-tone={tone}>
      {showLabel && <Label className="w-label">{label}</Label>}
      <SliderTrack className="track">
        {({ state }) => (
          <>
            <span className="fill" style={{ width: `${state.getThumbPercent(0) * 100}%` }} />
            <SliderThumb className="thumb" />
          </>
        )}
      </SliderTrack>
      {(start || middle || end) && (
        <div className="times"><span>{start}</span><span>{middle}</span><span>{end}</span></div>
      )}
    </AriaSlider>
  )
}
