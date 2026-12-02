import { defineConfig } from 'vite';
import { fileURLToPath } from 'node:url';

const shim = (f: string) => fileURLToPath(new URL(`./shims/${f}`, import.meta.url));

export default defineConfig({
  build: {
    target: 'es2022',
    outDir: fileURLToPath(new URL('../build', import.meta.url)),
    emptyOutDir: false,
    minify: true,
    lib: { entry: fileURLToPath(new URL('./sw.ts', import.meta.url)), formats: ['iife'], name: 'teauxdeauxSw', fileName: () => 'sw.js' },
  },
  // A service worker is a classic script; db/index.ts reads import.meta.url for its
  // migrations folder, which the fs shim recognises by name alone.
  define: { 'import.meta.url': 'self.location.href' },
  resolve: {
    alias: [
      { find: 'bun:sqlite', replacement: shim('bun-sqlite.ts') },
      { find: 'node:fs', replacement: shim('fs.ts') },
      { find: /^node:(path|os|url|crypto)$/, replacement: shim('node.ts') },
    ],
  },
});
