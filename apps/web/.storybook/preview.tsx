import type { Preview } from '@storybook/react-vite'
import '../src/ui/styles.css'
import theme from './theme'

const preview: Preview = {
  parameters: {
    layout: 'fullscreen',
    backgrounds: { disable: true },
    docs: { theme },
    options: {
      storySort: { order: ['Foundations', 'Primitives', 'Composites', 'Mobile', 'Screens', ['Listener', 'Admin']] },
    },
    viewport: {
      options: {
        desktop: { name: 'desktop 1440×900', styles: { width: '1440px', height: '900px' }, type: 'desktop' },
        phone: { name: 'phone 390×844', styles: { width: '390px', height: '844px' }, type: 'mobile' },
      },
    },
  },
  decorators: [
    (Story, ctx) =>
      ctx.parameters.layout === 'fullscreen' && ctx.title.startsWith('Screens') ? (
        <Story />
      ) : (
        <div style={{ padding: 32, minHeight: ctx.viewMode === 'docs' ? undefined : '100vh', background: 'var(--bg)' }}>
          <Story />
        </div>
      ),
  ],
}
export default preview
