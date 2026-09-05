/**
 * Server-sent events to connected tabs. Also the thing that lets sync polling pause
 * when no client is connected — an idle app must cost nothing.
 */
const clients = new Set<(data: string) => void>();

export function addClient(send: (data: string) => void): () => void {
  clients.add(send);
  return () => clients.delete(send);
}

export const clientCount = () => clients.size;

export function broadcast(payload: unknown) {
  const data = `data: ${JSON.stringify(payload)}\n\n`;
  for (const send of clients) {
    try { send(data); } catch { clients.delete(send); }
  }
}
