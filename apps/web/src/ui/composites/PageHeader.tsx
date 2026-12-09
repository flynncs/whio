import type { ReactNode } from 'react'
import './page-header.css'

/** every management page opens with this: h2, one line of context, md actions right, primary last.
 *  on touch the title moves to the mobile header and actions go full width. */
export function PageHeader({ title, description, actions }: { title: string; description?: ReactNode; actions?: ReactNode }) {
  return (
    <div className="w-ph">
      <div className="txt">
        <h1 className="w-h2">{title}</h1>
        {description && <p>{description}</p>}
      </div>
      {actions && <div className="acts">{actions}</div>}
    </div>
  )
}
