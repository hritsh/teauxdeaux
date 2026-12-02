// Imported first by sw.ts, so these exist before any server module evaluates.
const g = globalThis as any;
g.process ??= { env: { NODE_ENV: 'production' }, platform: 'browser', exit() {} };
// config.ts parses config.toml with Bun.TOML; there is no file here, so every
// section falls back to its defaults: no AI provider, TickTick off.
g.Bun ??= { TOML: { parse: () => ({}) } };
