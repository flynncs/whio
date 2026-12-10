import { createContext, useContext, type AnchorHTMLAttributes, type MouseEvent, type ReactNode } from 'react'

type Navigate = (href: string) => void
const NavigateContext = createContext<Navigate | null>(null)

/** the app passes its router's navigate here so library links don't reload the page. stories leave it out. */
export function LinkProvider({ navigate, children }: { navigate: Navigate; children: ReactNode }) {
  return <NavigateContext.Provider value={navigate}>{children}</NavigateContext.Provider>
}

/** every link inside src/ui. a real <a>, client-side navigation when a LinkProvider is present. */
export function UiLink({ href, onClick, ...rest }: AnchorHTMLAttributes<HTMLAnchorElement> & { href: string }) {
  const navigate = useContext(NavigateContext)
  const click = (e: MouseEvent<HTMLAnchorElement>) => {
    onClick?.(e)
    const plain = e.button === 0 && !e.metaKey && !e.ctrlKey && !e.shiftKey && !e.altKey && !rest.target
    if (navigate && plain && !e.defaultPrevented && href.startsWith('/')) {
      e.preventDefault()
      navigate(href)
    }
  }
  return <a href={href} onClick={click} {...rest} />
}
