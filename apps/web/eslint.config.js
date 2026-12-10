// lint rules that keep features and the app on the component library. see AGENTS.md.
import js from '@eslint/js'
import globals from 'globals'
import tseslint from 'typescript-eslint'
import reactHooks from 'eslint-plugin-react-hooks'

const rawValues = [
  { selector: 'Literal[value=/#[0-9a-fA-F]{3,8}\\b/]', message: 'no hex colours in features. use a theme colour (bg-s1, text-fg2…).' },
  { selector: 'Literal[value=/\\b\\d+px\\b/]', message: 'no px sizes in features. use the spacing scale or a theme size (h-ctl-md…).' },
  { selector: 'Literal[value=/-\\[(#|rgb|hsl|oklch|color-mix|var\\()/]', message: 'no arbitrary colours in classes. use a theme colour.' },
  { selector: 'JSXAttribute[name.name="style"]', message: 'no inline styles in features. use classes, or add a part to src/components/ui.' },
  { selector: 'JSXOpeningElement[name.name=/^(button|input|select|textarea|table|dialog|a)$/]', message: 'use the src/components/ui part instead of a raw element.' },
]

export default tseslint.config(
  { ignores: ['dist', 'storybook-static', 'src/api/schema.d.ts'] },
  {
    files: ['**/*.{ts,tsx}'],
    extends: [js.configs.recommended, ...tseslint.configs.recommended],
    languageOptions: { globals: globals.browser },
    plugins: { 'react-hooks': reactHooks },
    rules: {
      ...reactHooks.configs.recommended.rules,
      'react-hooks/set-state-in-effect': 'off',
    },
  },
  {
    files: ['src/features/**/*.{ts,tsx}', 'src/app/**/*.{ts,tsx}', 'src/player/**/*.{ts,tsx}', 'src/playlists/**/*.{ts,tsx}', 'src/main.tsx'],
    rules: {
      'no-restricted-syntax': ['error', ...rawValues],
      'no-restricted-imports': ['error', {
        patterns: [
          { group: ['react-aria-components', 'react-aria'], message: 'use the parts in @/components/ui, which wrap react aria.' },
          { group: ['tailwind-variants', 'tailwind-merge', 'clsx'], message: 'use cn() from @/lib/utils.' },
          { group: ['../*/**', '!../index'], message: 'no imports between features. share through src/components or src/api.' },
        ],
      }],
    },
  },
)
