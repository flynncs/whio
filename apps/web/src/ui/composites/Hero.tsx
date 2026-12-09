import type { ReactNode } from 'react'
import { Artwork } from '../primitives/Artwork'
import { Facts } from './Admin'
import './player.css'

/** album / playlist / artist header: cover, eyebrow, title, byline, actions, facts. */
export function Hero({ cover, art, eyebrow, title, by, byCover, actions, facts }: {
  cover?: string
  /** custom art, e.g. a Mosaic */
  art?: ReactNode
  eyebrow?: string
  title: ReactNode
  by?: string
  byCover?: string
  actions?: ReactNode
  facts?: Array<[string, ReactNode]>
}) {
  return (
    <div className="w-hero">
      {art ?? <Artwork src={cover} size={200} lift alt={typeof title === 'string' ? `Cover of ${title}` : ''} />}
      <div className="txt">
        {eyebrow && <span className="w-cap eyebrow">{eyebrow}</span>}
        <h1 className="w-h1">{title}</h1>
        {by && <a className="by" href="#artist">{byCover && <Artwork src={byCover} size={24} round />}{by}</a>}
        {actions && <div className="acts">{actions}</div>}
      </div>
      {facts && <Facts items={facts} />}
    </div>
  )
}
