import type { Meta, StoryObj } from '@storybook/react-vite'
import { Copy } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { FieldDescription, FieldError, Input, InputAddon, InputGroup, Label, TextArea } from '@/components/ui/field'
import { Kbd } from '@/components/ui/kbd'
import { NumberField, NumberFieldInput } from '@/components/ui/number-field'
import { FormStack } from '@/components/ui/page'
import { SearchField, SearchInput } from '@/components/ui/search-field'
import { TextField } from '@/components/ui/text-field'
import { BothDensities, Spec, Stack } from '../kit'

const meta = {
  title: 'Components/Field',
  component: TextField,
  tags: ['autodocs'],
  parameters: {
    docs: {
      description: {
        component: `
\`\`\`tsx
<TextField>
  <Label>Server url</Label>
  <Input className="font-mono" />
  <FieldDescription>where apps reach whio</FieldDescription>
  <FieldError />
</TextField>
\`\`\`

fields are composed from \`Label\`, \`Input\` / \`TextArea\`, \`FieldDescription\` and \`FieldError\` inside a \`TextField\`, \`SearchField\` or \`NumberField\`.
\`InputGroup\` holds an input with icons, \`InputAddon\` text or buttons beside it. mono (\`font-mono\`) for urls, paths, tokens and ids.

**don't** use the placeholder as the label.`,
      },
    },
  },
} satisfies Meta<typeof TextField>
export default meta
type Story = StoryObj<typeof meta>

export const States: Story = {
  render: () => (
    <div className="grid grid-cols-[repeat(2,320px)] gap-6">
      <TextField defaultValue="Symfonium · phone">
        <Label>Name</Label><Input /><FieldDescription>shown in your session list</FieldDescription>
      </TextField>
      <TextField defaultValue="https://music.example.nz">
        <Label>Server url</Label><Input className="font-mono" />
      </TextField>
      <TextField defaultValue="3f9a…c21e" isInvalid>
        <Label>Api key</Label><Input className="font-mono" /><FieldError>401 from last.fm, the key was rejected</FieldError>
      </TextField>
      <TextField defaultValue="/music" isDisabled>
        <Label>Library path</Label><Input className="font-mono" />
      </TextField>
    </div>
  ),
}

export const Search: Story = {
  render: () => (
    <Stack>
      <Spec title="in a toolbar, with the key that focuses it">
        <SearchField aria-label="Search library" trailing={<Kbd>/</Kbd>} className="w-70"><SearchInput placeholder="Search library" /></SearchField>
        <Button>Filter</Button>
      </Spec>
      <Spec title="with a scope">
        <SearchField aria-label="Search" trailing={<InputAddon>everything</InputAddon>} className="w-140"><SearchInput placeholder="Artists, albums, tracks" /></SearchField>
      </Spec>
    </Stack>
  ),
}

export const Group: Story = {
  name: 'InputGroup',
  parameters: { docs: { description: { story: 'an input with a button inside the same box. the secret field on facade accounts is built like this.' } } },
  render: () => (
    <TextField value="sym-phone-4k2" isReadOnly className="w-90">
      <Label>Username</Label>
      <InputGroup>
        <Input className="font-mono" />
        <Button size="sm" variant="ghost" className="-mr-1.5"><Copy />Copy</Button>
      </InputGroup>
    </TextField>
  ),
}

export const Multiline: Story = {
  render: () => (
    <TextField className="w-105">
      <Label>Taste notes</Label>
      <TextArea rows={4} placeholder="More 70s soul, less stadium rock." />
      <FieldDescription>Up to 1,000 characters.</FieldDescription>
    </TextField>
  ),
}

export const Number: Story = {
  name: 'NumberField',
  render: () => (
    <FormStack>
      <NumberField minValue={15} maxValue={100} defaultValue={50}>
        <Label>Playlist size</Label><NumberFieldInput unit="tracks" />
      </NumberField>
      <NumberField minValue={0} maxValue={8} defaultValue={2}>
        <Label>Rotating mixes</Label><NumberFieldInput /><FieldDescription>Daily mixes kept fresh for you.</FieldDescription>
      </NumberField>
    </FormStack>
  ),
}

export const Touch: Story = {
  render: () => (
    <BothDensities>
      <div className="flex flex-col gap-4 p-3">
        <SearchField aria-label="Search"><SearchInput placeholder="Search" /></SearchField>
        <TextField defaultValue="Kitchen speaker"><Label>Name</Label><Input /></TextField>
      </div>
    </BothDensities>
  ),
}
