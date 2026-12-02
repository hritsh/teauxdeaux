// bun pages/build.ts — the GitHub Pages build. Same SvelteKit app, plus a service
// worker that runs server/api in the browser. Output lands in build/, as on main.
import { $ } from 'bun';
import { copyFileSync, readFileSync, writeFileSync } from 'node:fs';

const BASE = process.env.BASE_PATH ?? '/teauxdeaux';
const out = (f: string) => new URL(`../build/${f}`, import.meta.url).pathname;

await $`BASE_PATH=${BASE} bunx vite build`;
await $`bunx vite build -c pages/vite.sw.config.ts`;
copyFileSync(new URL('../node_modules/sql.js/dist/sql-wasm.wasm', import.meta.url).pathname, out('sql-wasm.wasm'));
copyFileSync(new URL('./register.js', import.meta.url).pathname, out('register.js'));

// Gate SvelteKit's boot on the worker. Fail loudly if kit's boot script changes shape,
// rather than ship a page that races its own API.
let html = readFileSync(out('index.html'), 'utf8');
const before = html;
html = html
  .replace('</head>', '<script src="./register.js"></script></head>')
  .replace('Promise.all([', 'Promise.all([window.__swReady, ')
  .replace(/\.then\(\(\[kit, app\]\)/, '.then(([, kit, app])');
if (html === before || !html.includes('[, kit, app]') || !html.includes('__swReady,'))
  throw new Error('could not gate SvelteKit boot on the service worker — check build/index.html');
writeFileSync(out('index.html'), html);
writeFileSync(out('404.html'), html);
writeFileSync(out('.nojekyll'), '');
console.log(`pages build ready in build/ (base ${BASE})`);
