import { create } from 'storybook/theming'

// storybook chrome in whio colours, so docs and the canvas match the app.
export default create({
  base: 'dark',
  brandTitle: 'whio ui',
  fontBase: '"IBM Plex Sans", system-ui, sans-serif',
  fontCode: '"IBM Plex Mono", ui-monospace, monospace',
  colorPrimary: '#74a7e8',
  colorSecondary: '#74a7e8',
  appBg: '#0a0d13',
  appContentBg: '#0d1014',
  appPreviewBg: '#0d1014',
  appBorderColor: '#26292f',
  appBorderRadius: 0,
  textColor: '#e0e5ed',
  textMutedColor: '#888c94',
  barBg: '#0a0d13',
  inputBg: '#0a0d13',
  inputBorder: '#3a3d44',
})
