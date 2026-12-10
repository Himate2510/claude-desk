// Thin typed wrapper over the Tauri global (withGlobalTauri: true) — no bundler needed.
interface TauriGlobal {
  core: { invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown> };
  event: { listen: (name: string, cb: (e: { payload: unknown }) => void) => Promise<() => void> };
}
const T = (window as unknown as { __TAURI__: TauriGlobal }).__TAURI__;

export function invoke<R = unknown>(cmd: string, args?: Record<string, unknown>): Promise<R> {
  return T.core.invoke(cmd, args) as Promise<R>;
}
export function listen<P = any>(name: string, cb: (payload: P) => void): void {
  void T.event.listen(name, (e) => cb(e.payload as P));
}
export function openExternal(url: string): void {
  if (/^https?:\/\//i.test(url)) void invoke("plugin:opener|open_url", { url });
}

export interface AuthStatus { loggedIn: boolean; oauth: boolean; authMethod: string; email?: string; subscription?: string; detail: string }
export interface Tok { input: number; output: number; cacheRead: number; cacheWrite: number; turns?: number }
