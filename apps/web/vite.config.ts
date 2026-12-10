import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import { fileURLToPath } from 'node:url'

export default defineConfig({
  plugins: [react()],
  resolve: {
    alias: {
      '@api': fileURLToPath(new URL('./src/api', import.meta.url)),
      '@app': fileURLToPath(new URL('./src/app', import.meta.url)),
      '@features': fileURLToPath(new URL('./src/features', import.meta.url)),
      '@ui': fileURLToPath(new URL('./src/ui', import.meta.url)),
    },
  },
  // dev server proxies the api. WHIO_API=http://localhost:3100 for the dev profile.
  server: {
    proxy: Object.fromEntries(['/api', '/auth', '/playback'].map((p) => [p, process.env.WHIO_API ?? 'http://localhost:3000'])),
  },
})
