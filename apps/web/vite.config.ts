import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import { fileURLToPath } from 'node:url'

export default defineConfig({
  plugins: [react()],
  resolve: { alias: { '@ui': fileURLToPath(new URL('./src/ui', import.meta.url)) } },
  server: { proxy: { '/api': 'http://localhost:3000', '/auth': 'http://localhost:3000', '/playback': 'http://localhost:3000' } },
})
