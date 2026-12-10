// one 16px icon set. 1.4 stroke, square caps. transport icons and the heart are filled.
// need a new icon? add its path here, then add it to the icons story.
import type { SVGProps } from 'react'
import './icon.css'

const stroke = {
  home: <><path d="M2.5 7.5 8 3l5.5 4.5V13h-3.5V9.5h-4V13H2.5z"/></>,
  library: <><path d="M3 2.5v11M6.5 2.5v11M9.3 3.2l3.4 10"/></>,
  mixes: <><path d="M1.5 8h2.5l2-4.5 3 9 2-6 1 1.5h2.5"/></>,
  search: <><circle cx="7" cy="7" r="4.5"/><path d="m10.5 10.5 3.5 3.5"/></>,
  queue: <><path d="M2 3.5h12M2 7.5h12M2 11.5h7"/><path d="M11 10v4l3-2z" fill="currentColor" stroke="none"/></>,
  history: <><circle cx="8" cy="8" r="5.5"/><path d="M8 5v3.2l2.2 1.5"/></>,
  playlist: <><path d="M2 3.5h9M2 7.5h9M2 11.5h5"/><circle cx="11.5" cy="12" r="1.6"/><path d="M13.1 12V5.5"/></>,
  plus: <><path d="M8 3v10M3 8h10"/></>,
  minus: <><path d="M3 8h10"/></>,
  user: <><circle cx="8" cy="5.5" r="2.5"/><path d="M3 14c0-3 2.2-4.5 5-4.5s5 1.5 5 4.5"/></>,
  users: <><circle cx="6" cy="5.5" r="2.3"/><path d="M1.5 13.5c0-2.7 2-4 4.5-4s4.5 1.3 4.5 4"/><path d="M10.5 3.4a2.3 2.3 0 0 1 0 4.3M12 9.7c1.5.5 2.5 1.7 2.5 3.8"/></>,
  key: <><circle cx="5.5" cy="10.5" r="2.7"/><path d="M7.4 8.6 13 3M10.8 5.2l1.7 1.7"/></>,
  plug: <><path d="M6 2v3M10 2v3M4.5 5h7v2.5a3.5 3.5 0 0 1-7 0zM8 11v3"/></>,
  download: <><path d="M8 2.5v8M4.5 7 8 10.5 11.5 7M3 13.5h10"/></>,
  logs: <><rect x="2" y="3" width="12" height="10"/><path d="M4.5 6.5 6.5 8l-2 1.5M8 9.5h3"/></>,
  sliders: <><path d="M2 5h7M12 5h2M2 11h2M7 11h7"/><circle cx="10.5" cy="5" r="1.5"/><circle cx="5.5" cy="11" r="1.5"/></>,
  devices: <><rect x="1.5" y="3" width="9" height="7"/><path d="M4.5 13h3"/><rect x="12" y="6" width="2.5" height="7"/></>,
  check: <><path d="M3 8.5 6.5 12 13 4.5"/></>,
  x: <><path d="m4 4 8 8M12 4l-8 8"/></>,
  copy: <><rect x="5" y="5" width="8.5" height="8.5"/><path d="M3 10.5V2.5h7.5"/></>,
  edit: <><path d="m3 13 .6-2.8L11 2.8 13.2 5 5.8 12.4z"/></>,
  drag: <><g fill="currentColor" stroke="none"><circle cx="6" cy="4" r="1"/><circle cx="10" cy="4" r="1"/><circle cx="6" cy="8" r="1"/><circle cx="10" cy="8" r="1"/><circle cx="6" cy="12" r="1"/><circle cx="10" cy="12" r="1"/></g></>,
  more: <><g fill="currentColor" stroke="none"><circle cx="3.5" cy="8" r="1.2"/><circle cx="8" cy="8" r="1.2"/><circle cx="12.5" cy="8" r="1.2"/></g></>,
  down: <><path d="m4 6 4 4 4-4"/></>,
  right: <><path d="m6 4 4 4-4 4"/></>,
  left: <><path d="m10 4-4 4 4 4"/></>,
  lyrics: <><path d="M3 4h10M3 8h10M3 12h6"/></>,
  info: <><circle cx="8" cy="8" r="6"/><path d="M8 7.2V11"/><circle cx="8" cy="5" r=".6" fill="currentColor"/></>,
  volume: <><path d="M2.5 6h2.5L8.5 3v10L5 10H2.5z"/><path d="M11 5.5a3.5 3.5 0 0 1 0 5"/></>,
  speaker: <><rect x="4" y="1.5" width="8" height="13"/><circle cx="8" cy="9.5" r="2.2"/><circle cx="8" cy="4.5" r=".6" fill="currentColor"/></>,
  disc: <><circle cx="8" cy="8" r="6"/><circle cx="8" cy="8" r="1.5"/></>,
  refresh: <><path d="M13 8a5 5 0 1 1-1.5-3.6M13 2.5V5h-2.5"/></>,
  eye: <><path d="M1.5 8S4 3.5 8 3.5 14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8z"/><circle cx="8" cy="8" r="2"/></>,
  trash: <><path d="M2.5 4h11M6 4V2.5h4V4M4 4l.7 9.5h6.6L12 4"/></>,
  link: <><path d="M7 9a2.5 2.5 0 0 0 3.5 0l2.3-2.3a2.5 2.5 0 0 0-3.5-3.5L8.5 4M9 7a2.5 2.5 0 0 0-3.5 0L3.2 9.3a2.5 2.5 0 0 0 3.5 3.5l.8-.8"/></>,
  sidebar: <><rect x="1.5" y="2.5" width="13" height="11" rx="2"/><path d="M6 2.5v11"/></>,
  sparkle: <><path d="M8 1.5v4M8 10.5v4M1.5 8h4M10.5 8h4"/></>,
  grid: <><rect x="2" y="2" width="5" height="5"/><rect x="9" y="2" width="5" height="5"/><rect x="2" y="9" width="5" height="5"/><rect x="9" y="9" width="5" height="5"/></>,
  listv: <><path d="M2 4h12M2 8h12M2 12h12"/></>,
  filter: <><path d="M2 3.5h12M4.5 8h7M7 12.5h2"/></>,
  shield: <><path d="M8 1.5 13 3.5v4c0 3.3-2.2 5.6-5 7-2.8-1.4-5-3.7-5-7v-4z"/></>,
  warn: <><path d="M8 2 14.5 13.5h-13z"/><path d="M8 6.5v3.5"/><circle cx="8" cy="11.8" r=".6" fill="currentColor"/></>,
  shuffle: <><path d="M1 4h3l7 8h4M1 12h3l7-8h4"/></>,
  repeat: <><path d="M2 7V5h10M10 2.5 12.5 5 10 7.5M14 9v2H4M6 8.5 3.5 11 6 13.5"/></>,
} as const
const fill = {
  play: <><path d="M3.5 2v12l10-6z"/></>,
  pause: <><path d="M3.5 2h3.2v12H3.5zM9.3 2h3.2v12H9.3z"/></>,
  prev: <><path d="M2.5 2h2v12h-2zM14 2v12L5.5 8z"/></>,
  next: <><path d="M11.5 2h2v12h-2zM2 2v12l8.5-6z"/></>,
  heart: <><path d="M8 13.6 2.2 8A3.4 3.4 0 0 1 8 3.5 3.4 3.4 0 0 1 13.8 8z"/></>,
  heartOutline: null,
} as const

export type IconName = keyof typeof stroke | keyof typeof fill
export const iconNames = [...Object.keys(stroke), ...Object.keys(fill)] as IconName[]

export interface IconProps extends Omit<SVGProps<SVGSVGElement>, 'name'> {
  name: IconName
  size?: 10 | 12 | 14 | 16 | 18 | 20 | 22 | 24 | 26
}

export function Icon({ name, size = 16, className, ...rest }: IconProps) {
  const cls = className ? `w-icon ${className}` : 'w-icon'
  if (name === 'heartOutline') {
    return (
      <svg className={cls} width={size} height={size} viewBox="0 0 16 16" aria-hidden="true" {...rest}>
        <path d="M8 13.6 2.2 8A3.4 3.4 0 0 1 8 3.5 3.4 3.4 0 0 1 13.8 8z" fill="none" stroke="currentColor" strokeWidth={1.4} />
      </svg>
    )
  }
  if (name in fill) {
    return (
      <svg className={cls} width={size} height={size} viewBox="0 0 16 16" aria-hidden="true" {...rest}>
        <g fill="currentColor">{fill[name as keyof typeof fill]}</g>
      </svg>
    )
  }
  return (
    <svg className={cls} width={size} height={size} viewBox="0 0 16 16" aria-hidden="true" {...rest}>
      <g fill="none" stroke="currentColor" strokeWidth={1.4} strokeLinecap="square">
        {stroke[name as keyof typeof stroke]}
      </g>
    </svg>
  )
}
