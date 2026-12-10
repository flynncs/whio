// lint rules that keep features on the component library. see AGENTS.md.
import js from '@eslint/js'
import globals from 'globals'
import tseslint from 'typescript-eslint'
import reactHooks from 'eslint-plugin-react-hooks'

const rawValues = [
  { selector: 'Literal[value=/#[0-9a-fA-F]{3,8}\\b/]', message: 'no hex colours in features. use a token (var(--…)) or a component prop.' },
  { selector: 'Literal[value=/\\b\\d+px\\b/]', message: 'no px sizes in features. use a token or a component prop.' },
  { selector: 'JSXAttribute[name.name="style"]', message: 'no inline styles in features. compose src/ui components; add a variant there if one is missing.' },
  { selector: 'JSXOpeningElement[name.name=/^(button|input|select|textarea|table|dialog)$/]', message: 'use the src/ui component instead of a raw element.' },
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
    files: ['src/features/**/*.{ts,tsx}', 'src/app/**/*.{ts,tsx}', 'src/main.tsx'],
    rules: {
      'no-restricted-syntax': ['error', ...rawValues],
      'no-restricted-imports': ['error', {
        patterns: [
          { group: ['**/ui/*', '!**/ui/index', '@ui/*'], message: 'import from @ui only, not its internals.' },
          { group: ['react-aria-components', 'react-aria'], message: 'features use @ui, which wraps react aria.' },
          { group: ['../*/**', '!../index'], message: 'no imports between features. share through src/ui or src/api.' },
        ],
      }],
    },
  },
)
