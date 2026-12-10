import { Copy } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Input, InputGroup, Label } from '@/components/ui/field'
import { TextField } from '@/components/ui/text-field'

/** a facade login, shown once after create or new password, with copy buttons. */
export function SecretReveal({ username, password, onCopy }: { username: string; password: string; onCopy?: (what: 'username' | 'password') => void }) {
  const field = (label: string, value: string, what: 'username' | 'password') => (
    <TextField value={value} isReadOnly>
      <Label>{label}</Label>
      <InputGroup>
        <Input className="font-mono" />
        <Button size="sm" variant="ghost" className="-mr-1.5" onPress={() => onCopy?.(what)}><Copy />Copy</Button>
      </InputGroup>
    </TextField>
  )
  return (
    <div className="flex max-w-140 flex-col gap-3">
      {field('username', username, 'username')}
      {field('password · shown once', password, 'password')}
      <p className="text-small text-fg2">Copy it into the app now. You won't see it again. If you lose it, give the account a new password.</p>
    </div>
  )
}
