import react from '@vitejs/plugin-react';
import { defineConfig } from 'vitest/config';

export default defineConfig({
  plugins: [react()],
  // Tauri expects this address: see `devUrl` in src-tauri/tauri.conf.json.
  server: { host: '127.0.0.1', port: 1430, strictPort: true },
  build: {
    target: 'chrome120',
    // The content policy allows no data: fonts or scripts.
    assetsInlineLimit: 0,
  },
  test: { environment: 'jsdom', setupFiles: ['./tests/setup.ts'], include: ['tests/**/*.test.{ts,tsx}'] },
});
