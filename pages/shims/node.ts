// node:path, node:os, node:url and node:crypto, as far as server/ uses them.
const clean = (s: string) => s.replace(/\/+/g, '/').replace(/(.)\/$/, '$1');
export const join = (...parts: string[]) => clean(parts.filter(Boolean).join('/'));
export const dirname = (p: string) => p.slice(0, Math.max(1, p.lastIndexOf('/'))) || '/';
export const basename = (p: string) => p.slice(p.lastIndexOf('/') + 1);
export const extname = (p: string) => { const b = basename(p); const i = b.lastIndexOf('.'); return i > 0 ? b.slice(i) : ''; };

export const homedir = () => '/home';

export const fileURLToPath = (u: string | URL) => new URL(String(u)).pathname;

class Bytes extends Uint8Array {
  // @ts-expect-error node's Buffer#toString takes an encoding
  override toString(enc?: string) {
    if (enc === 'hex') return Array.from(this, b => b.toString(16).padStart(2, '0')).join('');
    const b64 = btoa(String.fromCharCode(...this));
    return enc === 'base64url' ? b64.replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '') : b64;
  }
}
export const randomBytes = (n: number) => globalThis.crypto.getRandomValues(new Bytes(n));
export const randomUUID = () => globalThis.crypto.randomUUID();

export default { join, dirname, basename, extname, homedir, fileURLToPath, randomBytes, randomUUID };
