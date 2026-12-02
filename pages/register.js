// Injected ahead of SvelteKit's boot script. The app's first request is GET
// /api/state, so it must not start until the service worker controls the page.
window.__swReady = (async () => {
  if (!('serviceWorker' in navigator)) {
    document.body.textContent = 'teauxdeaux needs service workers, which this browser has disabled.';
    return new Promise(() => {});
  }
  await navigator.serviceWorker.register(new URL('sw.js', document.baseURI), { scope: './' });
  if (navigator.serviceWorker.controller) return;
  await new Promise(ok => navigator.serviceWorker.addEventListener('controllerchange', ok, { once: true }));
})();
