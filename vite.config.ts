import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ['**/src-tauri/**', '**/_bmad-output/**'],
    },
  },
  build: {
    target: 'es2022',
    minify: 'esbuild',
    sourcemap: false,
    cssCodeSplit: false,
    rollupOptions: {
      output: {
        manualChunks(id) {
          const normalized = id.replace(/\\/g, '/');
          // Keep all stylesheets in the entry chunk (`cssCodeSplit: false`) so Rollup
          // preserves exact `fonts.css -> tokens.css -> themes.css -> view CSS` cascade order.
          if (normalized.endsWith('.css')) {
            return undefined;
          }
          if (normalized.includes('/src/components/explorer/')) {
            return 'view-explorer';
          }
          if (normalized.includes('/src/components/taskmanager/')) {
            return 'view-task-manager';
          }
          if (normalized.includes('/node_modules/pdfjs-dist/')) {
            return 'vendor-pdfjs';
          }
          if (
            normalized.includes('/node_modules/react/') ||
            normalized.includes('/node_modules/react-dom/') ||
            normalized.includes('/node_modules/scheduler/') ||
            normalized.includes('/node_modules/@tauri-apps/')
          ) {
            return 'vendor-react';
          }
          if (
            normalized.includes('/src/lib/') ||
            normalized.includes('/src/components/Icons.tsx')
          ) {
            return 'app-logic';
          }
          return undefined;
        },
      },
    },
  },
});
