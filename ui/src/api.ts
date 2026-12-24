type Handler = (d: any) => void;
declare global { interface Window { ipc?: { postMessage(s: string): void }; __vv?: (m: [string, any]) => void } }
const waiting = new Map<number, { ok: Handler; no: Handler }>();
const handlers = new Map<string, Set<Handler>>();
let n = 0;

window.__vv = ([name, data]) => {
  if (name === "reply") {
    const w = waiting.get(data.id);
    waiting.delete(data.id);
    if (w) "error" in data ? w.no(new Error(data.error)) : w.ok(data.ok);
  } else handlers.get(name)?.forEach((h) => h(data));
};

export function on(name: string, h: Handler) {
  if (!handlers.has(name)) handlers.set(name, new Set());
  handlers.get(name)!.add(h);
  return () => void handlers.get(name)!.delete(h);
}

/** Ask the program and wait for the answer. */
export function ask<T = any>(cmd: string, args: object = {}): Promise<T> {
  const id = ++n;
  return new Promise((ok, no) => {
    waiting.set(id, { ok, no });
    window.ipc?.postMessage(JSON.stringify({ id, cmd, args }));
  });
}
