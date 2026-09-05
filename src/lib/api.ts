const j = async (res: Response) => {
  if (res.status === 204) return null;
  const text = await res.text();
  const data = text ? JSON.parse(text) : null;
  if (!res.ok) throw new ApiError(data?.error ?? res.statusText, res.status);
  return data;
};

export class ApiError extends Error {
  constructor(message: string, public status: number) { super(message); }
}

const send = (method: string) => (path: string, body?: unknown, signal?: AbortSignal) =>
  fetch(`/api${path}`, {
    method,
    headers: body ? { 'Content-Type': 'application/json' } : undefined,
    body: body ? JSON.stringify(body) : undefined,
    signal,
  }).then(j);

export const api = {
  get: (path: string, signal?: AbortSignal) => fetch(`/api${path}`, { signal }).then(j),
  post: send('POST'),
  patch: send('PATCH'),
  del: send('DELETE'),
  async upload(file: File) {
    const fd = new FormData();
    fd.append('file', file);
    return fetch('/api/images', { method: 'POST', body: fd }).then(j);
  },
};
