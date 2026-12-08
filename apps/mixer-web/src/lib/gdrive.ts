// Google Drive da biblioteca: chamadas HTTP e estado (espelho de sona-server/src/cloud).
import { useCallback, useEffect, useState } from 'react';
import { call, type Browse } from './player';

export interface DriveJob {
  id: number;
  folder: string;
  name: string;
  state: 'baixando' | 'conferindo' | 'pronto' | 'erro';
  done: number;
  total: number;
  error: string | null;
  song: string | null;
  failed: { file: string; error: string }[];
}

export interface DriveStatus {
  configured: boolean;
  connected: boolean;
  client_id: string;
  jobs: DriveJob[];
}

export interface DriveBrowse extends Omit<Browse, 'parent'> {
  name: string;
  audio: number;
  multitrack: boolean;
}

export const driveApi = {
  status: () => call<DriveStatus>('GET', '/api/cloud/gdrive'),
  credentials: (client_id: string, client_secret: string) => call<DriveStatus>('POST', '/api/cloud/gdrive/credentials', { client_id, client_secret }),
  start: () => call<{ url: string }>('POST', '/api/cloud/gdrive/start'),
  disconnect: () => call<DriveStatus>('POST', '/api/cloud/gdrive/disconnect'),
  browse: (path: string) => call<DriveBrowse>('GET', `/api/cloud/gdrive/browse?path=${encodeURIComponent(path)}`),
  importFolder: (folder: string, name: string) => call<{ job: number }>('POST', '/api/cloud/gdrive/import', { folder, name }),
};

/** Estado do Drive; consulta de tempos em tempos enquanto há login ou download em andamento. */
export function useDrive(waiting = false) {
  const [status, setStatus] = useState<DriveStatus | null>(null);
  const refresh = useCallback(async () => {
    try {
      setStatus(await driveApi.status());
    } catch {
      /* sem servidor: mantém o último estado */
    }
  }, []);
  const busy = waiting || (status?.jobs.some((j) => j.state === 'baixando' || j.state === 'conferindo') ?? false);
  useEffect(() => {
    void refresh();
  }, [refresh]);
  useEffect(() => {
    if (!busy) return;
    const t = setInterval(() => void refresh(), 1500);
    return () => clearInterval(t);
  }, [busy, refresh]);
  return { status, refresh, setStatus };
}
