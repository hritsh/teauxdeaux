import adapter from '@sveltejs/adapter-static';
import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';

export default {
  preprocess: vitePreprocess(),
  kit: {
    // A single-user local app: no SSR, no server routes here. Bun serves the built
    // files and owns every piece of data.
    adapter: adapter({ fallback: 'index.html', strict: false }),
    alias: { $shared: './shared' },
  },
};
