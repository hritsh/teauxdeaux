import { randomBytes } from 'node:crypto';

/**
 * Lexicographically sortable, collision-resistant id: 8 chars of base36 time
 * followed by 8 random. Sorting by id approximates creation order, which is handy
 * in the few places we need a stable tiebreak.
 */
export function newId(): string {
  const t = Date.now().toString(36).padStart(8, '0');
  return t + randomBytes(5).toString('hex').slice(0, 8);
}
