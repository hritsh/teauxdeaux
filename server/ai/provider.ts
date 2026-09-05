/**
 * Stage-2 quick-capture enrichment.
 *
 * One module speaking the OpenAI-compatible /chat/completions shape, so OpenRouter,
 * Gemini's compat endpoint, Groq, and a local server are all a config change.
 * Keys never leave the server.
 *
 * The contract with the UI: this is ADDITIVE and OPTIONAL. It only fills fields the
 * local parse left blank, and the user may commit before it returns. A null provider
 * is a fully supported configuration.
 */
import { loadConfig, aiEnabled } from '../lib/config.ts';
import { log } from '../lib/log.ts';
import type { Chip, ParseResult, Daypart } from '../../shared/parse.ts';

export interface Vocabulary {
  categories: string[];
  sublists: { name: string; category: string; emoji?: string | null }[];
  tags: string[];
}

const SCHEMA = {
  type: 'object',
  additionalProperties: false,
  properties: {
    sublist: { type: ['string', 'null'], description: 'Best-fitting existing sublist name, or null.' },
    sublist_is_new: { type: 'boolean', description: 'True only if nothing existing fits and a new list is warranted.' },
    tags: { type: 'array', items: { type: 'string' }, description: 'Existing tag names that apply. Usually empty.' },
    new_tags: { type: 'array', items: { type: 'string' }, description: 'Proposed new tags. Usually empty.' },
    daypart: { type: ['string', 'null'], enum: ['morning', 'afternoon', 'evening', 'night', null] },
    is_urgent: { type: 'boolean' },
    is_important: { type: 'boolean' },
    title: { type: ['string', 'null'], description: 'Cleaned-up title, or null to keep the original.' },
  },
  required: ['sublist', 'sublist_is_new', 'tags', 'new_tags', 'daypart', 'is_urgent', 'is_important', 'title'],
} as const;

function prompt(text: string, local: ParseResult, vocab: Vocabulary): string {
  const blank = (k: string, v: unknown) => (v == null || (Array.isArray(v) && !v.length) ? k : null);
  const missing = [
    blank('sublist', local.sublist), blank('tags', local.tags),
    blank('daypart', local.daypart ?? (local.dueTime ? 'set' : null)),
    !local.isUrgent && !local.isImportant ? 'urgency/importance' : null,
  ].filter(Boolean);

  return [
    'You route a quick-capture line into an existing personal task system.',
    '',
    `Categories: ${vocab.categories.join(', ') || '(none)'}`,
    `Sublists: ${vocab.sublists.map(s => `${s.name} (in ${s.category})`).join(', ') || '(none)'}`,
    `Tags: ${vocab.tags.join(', ') || '(none)'}`,
    '',
    `Input: ${JSON.stringify(text)}`,
    `Already determined locally: ${JSON.stringify({
      title: local.title, dueDate: local.dueDate, dueTime: local.dueTime,
      daypart: local.daypart, tags: local.tags, sublist: local.sublist,
      isUrgent: local.isUrgent, isImportant: local.isImportant,
    })}`,
    '',
    `Fill in only what is still blank: ${missing.join(', ') || '(nothing — return nulls/false)'}.`,
    'Map onto the names listed above. Only propose a new list or tag when nothing existing fits.',
    'Do not invent dates or times; those are handled locally.',
    'is_urgent means it has a hard deadline that is imminent. is_important means it materially',
    'matters if it never gets done. Most tasks are NEITHER — these two flags drive an Eisenhower',
    'matrix, so setting them liberally makes the matrix useless. Default both to false.',
    'Be conservative throughout: returning nulls and false is the correct answer when unsure.',
  ].join('\n');
}

export async function enrich(
  text: string,
  local: ParseResult,
  vocab: Vocabulary,
  signal?: AbortSignal,
): Promise<Chip[]> {
  if (!aiEnabled()) return [];
  const cfg = loadConfig().ai;
  const body: any = {
    model: cfg.model,
    max_tokens: cfg.max_tokens,
    temperature: 0,
    messages: [
      { role: 'system', content: 'You return only structured JSON. No prose.' },
      { role: 'user', content: prompt(text, local, vocab) },
    ],
    response_format: { type: 'json_schema', json_schema: { name: 'capture', strict: true, schema: SCHEMA } },
  };

  const t0 = performance.now();
  let out: any;
  try {
    out = await post(cfg, body, signal);
  } catch (e: any) {
    // Not every OpenAI-compatible endpoint implements json_schema; json_object is
    // the widely supported fallback.
    if (e.status === 400) {
      body.response_format = { type: 'json_object' };
      body.messages[0].content += ` Respond with JSON matching: ${JSON.stringify(SCHEMA.properties)}`;
      try { out = await post(cfg, body, signal); }
      catch (e2: any) { log('ai', `enrich failed: ${e2.message}`, e2.body); return []; }
    } else {
      if (e.name !== 'AbortError') log('ai', `enrich failed: ${e.message}`, e.body);
      return [];
    }
  }

  const ms = Math.round(performance.now() - t0);
  const content = out?.choices?.[0]?.message?.content;
  log('ai', `enrich ${ms}ms model=${cfg.model}`, { input: text, local: local.title, raw: content });

  let parsed: any;
  try { parsed = JSON.parse(content); }
  catch { log('ai', 'enrich returned unparseable content', content); return []; }

  return toChips(parsed, local, vocab);
}

function toChips(r: any, local: ParseResult, vocab: Vocabulary): Chip[] {
  const chips: Chip[] = [];
  const known = new Set(vocab.sublists.map(s => s.name.toLowerCase()));
  const knownTags = new Set(vocab.tags.map(t => t.toLowerCase()));

  if (!local.sublist && typeof r.sublist === 'string' && r.sublist.trim()) {
    const name = r.sublist.trim();
    chips.push({
      kind: 'sublist', label: name, value: name, source: 'ai',
      isNew: !!r.sublist_is_new || !known.has(name.toLowerCase()),
    });
  }
  // The sublist vocabulary doubles as the tag vocabulary, so the model routinely
  // returns the same name in both fields. One chip per concept, not two.
  const chosenList = (chips.find(c => c.kind === 'sublist')?.value ?? local.sublist ?? '')
    .toString().toLowerCase();

  for (const t of [...(r.tags ?? []), ...(r.new_tags ?? [])]) {
    if (typeof t !== 'string' || !t.trim()) continue;
    const name = t.trim().replace(/^#/, '');
    if (name.toLowerCase() === chosenList) continue;
    if (local.tags.some(x => x.toLowerCase() === name.toLowerCase())) continue;
    if (chips.some(c => c.kind === 'tag' && String(c.value).toLowerCase() === name.toLowerCase())) continue;
    chips.push({ kind: 'tag', label: name, value: name, source: 'ai', isNew: !knownTags.has(name.toLowerCase()) });
  }
  if (!local.daypart && !local.dueTime && r.daypart)
    chips.push({ kind: 'daypart', label: r.daypart, value: r.daypart as Daypart, source: 'ai' });
  if (!local.isUrgent && r.is_urgent)
    chips.push({ kind: 'urgent', label: 'urgent', value: true, source: 'ai' });
  if (!local.isImportant && r.is_important)
    chips.push({ kind: 'important', label: 'important', value: true, source: 'ai' });

  return chips;
}

async function post(cfg: any, body: any, signal?: AbortSignal) {
  const res = await fetch(`${cfg.base_url.replace(/\/$/, '')}/chat/completions`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${cfg.api_key}` },
    body: JSON.stringify(body),
    signal,
  });
  const text = await res.text();
  if (!res.ok) {
    const err: any = new Error(`provider ${res.status}`);
    err.status = res.status; err.body = text.slice(0, 500);
    throw err;
  }
  return JSON.parse(text);
}

export { aiEnabled };
