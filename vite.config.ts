import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vite';

export default defineConfig({
  plugins: [sveltekit()],
  server: {
    port: 5173,
    proxy: {
      '/api': { target: 'http://localhost:4321', ws: false },
      '/images': 'http://localhost:4321',
    },
  },
  build: { target: 'es2022' },
});
