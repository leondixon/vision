import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { fileURLToPath } from 'node:url';

export default defineConfig({
  base: './',
  plugins: [svelte()],
  server: {
    host: '127.0.0.1',
    port: 4000,
    strictPort: true,
    proxy: {
      '/api': {
        target: 'http://127.0.0.1:47821',
        changeOrigin: true
      }
    }
  },
  build: {
    outDir: 'dist',
    emptyOutDir: true,
    rollupOptions: {
      input: {
        main: fileURLToPath(new URL('./index.html', import.meta.url)),
        'quick-entry': fileURLToPath(new URL('./quick-entry.html', import.meta.url))
      },
      output: {
        manualChunks(id) {
          if (id.includes('node_modules/highlight.js/')) return 'vendor-hljs';
          if (id.includes('node_modules/lucide-svelte/')) return 'vendor-icons';
        }
      }
    }
  }
});
