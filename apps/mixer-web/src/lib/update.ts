import { tokenStore } from './store';

/** Estado da atualização automática (espelho de `GET /api/update`). */
export interface UpdateStatus {
  enabled: boolean;
  checking: boolean;
  ready: { version: string; build: string } | null;
  error: string | null;
  current: string;
  /** Só neste computador, com o app desktop: "Reiniciar e atualizar". */
  can_install: boolean;
}

const headers = () => ({ Authorization: `Bearer ${tokenStore.get()}` });

export async function getUpdate(): Promise<UpdateStatus | null> {
  try {
    const r = await fetch('/api/update', { headers: headers(), cache: 'no-store' });
    return r.ok ? ((await r.json()) as UpdateStatus) : null;
  } catch {
    return null;
  }
}

export async function checkUpdate(): Promise<UpdateStatus | null> {
  try {
    const r = await fetch('/api/update/check', { method: 'POST', headers: headers() });
    return r.ok ? ((await r.json()) as UpdateStatus) : null;
  } catch {
    return null;
  }
}

export async function installUpdate(): Promise<string | null> {
  try {
    const r = await fetch('/api/update/install', { method: 'POST', headers: headers() });
    if (r.ok) return null;
    return ((await r.json().catch(() => ({}))) as { error?: string }).error ?? 'Não consegui reiniciar para atualizar.';
  } catch {
    // O app fechou antes de responder: é o esperado.
    return null;
  }
}
