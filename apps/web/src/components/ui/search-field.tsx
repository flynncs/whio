import { SearchField as AriaSearchField, type SearchFieldProps } from 'react-aria-components'
import { Search, X } from 'lucide-react'
import type { ReactNode } from 'react'
import { cn } from '@/lib/utils'
import { Button } from './button'
import { Input, InputGroup, fieldClass } from './field'

/**
 * the search box. put a Kbd or InputAddon in `trailing` (shown while empty).
 *
 * <SearchField aria-label="Search library" trailing={<Kbd>/</Kbd>}>
 *   <Input placeholder="Search" />
 * </SearchField>
 */
export function SearchField({ className, children, trailing, ...props }: SearchFieldProps & { trailing?: ReactNode }) {
  return (
    <AriaSearchField data-slot="search-field" className={cn(fieldClass, className as string)} {...props}>
      {(rp) => (
        <InputGroup className="[&_input::-webkit-search-cancel-button]:hidden">
          <Search />
          {typeof children === 'function' ? children(rp) : children}
          {rp.isEmpty ? trailing : <Button size="icon-sm" variant="ghost" className="-mr-1.5" aria-label="Clear search"><X /></Button>}
        </InputGroup>
      )}
    </AriaSearchField>
  )
}

export { Input as SearchInput }
