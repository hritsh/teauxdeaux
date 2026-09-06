import { existsSync, mkdirSync, writeFileSync, readFileSync } from 'node:fs';
import { randomBytes } from 'node:crypto';
import { configPath, dataDir } from './paths.ts';

export interface Config {
  server: { port: number };
  ai: { provider: string | null; base_url: string; model: string; api_key: string; max_tokens: number };
  ticktick: {
    enabled: boolean; username: string; password: string; cookie: string;
    poll_seconds: number; project_id: string;
  };
  ingest: { secret: string };
  reminders: { enabled: boolean; poll_seconds: number; osascript: boolean };
}

const TEMPLATE = (secret: string) => `# teauxdeaux configuration
# API keys live here and are NEVER shipped to the browser. The UI calls our server;
# our server calls the provider.

[server]
port = 4321

[ai]
# Any OpenAI-compatible /chat/completions endpoint: OpenRouter, Gemini's compat
# endpoint, Groq, or a local server. Leave provider empty to disable the AI pass —
# the app stays fully functional, quick capture just uses the local parse only.
provider = ""
base_url = "https://generativelanguage.googleapis.com/v1beta/openai"
model = "gemini-flash-lite-latest"
api_key = ""
max_tokens = 400

[ticktick]
# Set enabled = true once credentials are filled in. Until then the sync worker
# stays asleep and nothing is queued.
enabled = false
username = ""
password = ""
cookie = ""          # the 't' session cookie, as an alternative to username/password
poll_seconds = 120
project_id = ""      # blank = Inbox

[ingest]
# Shared secret for POST /api/ingest (Raycast, Shortcuts, shell).
secret = "${secret}"

[reminders]
enabled = true
poll_seconds = 30
# Desktop notifications from the server, which work with the tab closed. Off by
# default: the preferred delivery path is TickTick's own mobile notification, and
# an unasked-for banner is worse than a missed one.
osascript = false
`;

const DEFAULTS: Config = {
  server: { port: 4321 },
  ai: { provider: null, base_url: '', model: '', api_key: '', max_tokens: 400 },
  ticktick: { enabled: false, username: '', password: '', cookie: '', poll_seconds: 120, project_id: '' },
  ingest: { secret: '' },
  reminders: { enabled: true, poll_seconds: 30, osascript: false },
};

// Keyed by path, not a single slot: the test runner executes every file in one
// process, so a single cached config leaks the first file's settings into every
// other file. That is exactly how the reminder suite ended up firing real macOS
// notifications despite setting osascript = false.
const cache = new Map<string, Config>();

export function loadConfig(force = false): Config {
  const p = configPath();
  if (!force && cache.has(p)) return cache.get(p)!;
  if (!existsSync(p)) {
    mkdirSync(dataDir(), { recursive: true });
    const secret = randomBytes(24).toString('base64url');
    writeFileSync(p, TEMPLATE(secret), { mode: 0o600 });
    console.log(`\n  created ${p}`);
    console.log(`  ingest secret: ${secret}\n`);
  }
  const raw = Bun.TOML.parse(readFileSync(p, 'utf8')) as any;
  const cfg: Config = {
    server: { ...DEFAULTS.server, ...raw.server },
    ai: { ...DEFAULTS.ai, ...raw.ai, provider: raw.ai?.provider || null },
    ticktick: { ...DEFAULTS.ticktick, ...raw.ticktick },
    ingest: { ...DEFAULTS.ingest, ...raw.ingest },
    reminders: { ...DEFAULTS.reminders, ...raw.reminders },
  };
  cache.set(p, cfg);
  return cfg;
}

export const aiEnabled = () => {
  const c = loadConfig().ai;
  return !!(c.provider && c.api_key && c.base_url && c.model);
};
export const syncEnabled = () => {
  const c = loadConfig().ticktick;
  return !!(c.enabled && (c.cookie || (c.username && c.password)));
};
