// app entry. screens are built in storybook first (src/stories/screens) and
// move into src/features/<name> as they get wired to the api.
import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { AppShell, EmptyState, Page, PageHeader, Sidebar, Toasts, type NavGroup } from '@ui'

const nav: NavGroup[] = [
  { label: 'listen', links: [{ id: 'home', label: 'Home', icon: 'home' }, { id: 'library', label: 'Library', icon: 'library' }] },
]

function App() {
  return (
    <>
      <AppShell
        sidebar={<Sidebar groups={nav} current="home" user={{ name: 'you' }} />}
        main={
          <Page label="Home" header={<PageHeader title="whio" description="the web app is being built screen by screen." />}>
            <EmptyState icon="sparkle" title="Nothing here yet" body="Screens live in storybook until they're wired to the api. Run npm run storybook." />
          </Page>
        }
        touch={{ tab: 'home' }}
      />
      <Toasts />
    </>
  )
}

createRoot(document.getElementById('root')!).render(<StrictMode><App /></StrictMode>)
