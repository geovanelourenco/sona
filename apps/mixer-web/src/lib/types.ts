// Espelho de sona-core/src/config.rs. Mude os dois juntos.

export type SourceMap = { kind: 'none' } | { kind: 'mono'; input: number } | { kind: 'stereo'; left: number; right: number };
export type EqBandKind = 'peaking' | 'low_shelf' | 'high_shelf';
export type BusKind = 'broadcast' | 'pa_return' | 'recording' | 'monitor' | 'group';

export interface EqBand { enabled: boolean; kind: EqBandKind; freq_hz: number; gain_db: number; q: number }
export interface EqConfig { enabled: boolean; high_pass_enabled: boolean; high_pass_hz: number; bands: EqBand[] }
export interface GateConfig { enabled: boolean; threshold_db: number; range_db: number; attack_ms: number; hold_ms: number; release_ms: number }
export interface CompConfig { enabled: boolean; threshold_db: number; ratio: number; knee_db: number; attack_ms: number; release_ms: number; makeup_db: number }
export interface SendConfig { bus: number; enabled: boolean; level_db: number; pre_fader: boolean }

export interface ChannelConfig {
  name: string;
  /** Etiquetas livres ("Vocal", "Banda"…). */
  tags?: string[];
  /** Cor própria (#rrggbb). Vazia: vale a cor da primeira tag. */
  color?: string;
  source: SourceMap;
  trim_db: number;
  polarity_invert: boolean;
  gate: GateConfig;
  eq: EqConfig;
  comp: CompConfig;
  fader_db: number;
  mute: boolean;
  pan: number;
  sends: SendConfig[];
  /** Em cena guardada: o que ela muda (bits de SCOPE). */
  scope?: number;
  /** Recall Safe: o que nenhuma cena muda neste canal. */
  safe?: number;
  /** Grupos DCA de que o canal participa (bit i = DCA i+1). */
  dca?: number;
  /** Mute Safe: o mute dos grupos e o "mutar todos" não calam o canal. */
  mute_safe?: boolean;
}

/** Categorias de cena (bits de `scope` e `safe`). Espelho de sona_core::scope. */
export const SCOPE = { FADER: 1, MUTE: 2, PAN: 4, INPUT: 8, HIGH_PASS: 16, EQ: 32, GATE: 64, COMP: 128, SENDS: 256, SOURCE: 512, NAME: 1024 } as const;
export const SCOPE_ALL = 2047;
export const SCOPE_DEFAULT = SCOPE_ALL & ~SCOPE.SOURCE; // tudo menos a fonte
export const SCOPE_CATEGORIES: { bit: number; name: string; bus: boolean }[] = [
  { bit: SCOPE.FADER, name: 'Faders', bus: true },
  { bit: SCOPE.MUTE, name: 'Mute', bus: true },
  { bit: SCOPE.PAN, name: 'Pan', bus: false },
  { bit: SCOPE.INPUT, name: 'Entrada', bus: false },
  { bit: SCOPE.HIGH_PASS, name: 'Passa-altas', bus: false },
  { bit: SCOPE.EQ, name: 'EQ', bus: false },
  { bit: SCOPE.GATE, name: 'Gate', bus: false },
  { bit: SCOPE.COMP, name: 'Compres.', bus: false },
  { bit: SCOPE.SENDS, name: 'Envios', bus: true },
  { bit: SCOPE.SOURCE, name: 'Fonte (patch)', bus: false },
  { bit: SCOPE.NAME, name: 'Nome e tags', bus: false },
];

export interface OutputPair { left: number; right: number }
export interface MonitorConfig { follow: number | null; solo: number[]; solo_mode: 'pfl' | 'afl' }
export interface BusConfig {
  name: string;
  kind: BusKind;
  enabled: boolean;
  fader_db: number;
  mute: boolean;
  limiter: { enabled: boolean; ceiling_db: number; release_ms: number };
  outputs: OutputPair[];
  bus_sends: { bus: number; level_db: number }[];
  monitor: MonitorConfig | null;
  scope?: number;
  safe?: number;
}

export interface DcaConfig { name: string; fader_db: number; mute: boolean }
export const DCA_COUNT = 8;
export interface MixerConfig { version: number; channels: ChannelConfig[]; buses: BusConfig[]; dcas?: DcaConfig[] }
export interface Port { index: number; name: string; device: string; domain: number; present: boolean; connected: boolean }
export interface Issue { code: string; path: string; message: string }

export interface ServerState {
  rev: number;
  mixer: MixerConfig;
  scenes: string[];
  scene_songs?: Record<string, string>;
  scene_scopes?: Record<string, { channels: number[]; buses: number[] }>;
  validation: { errors: Issue[]; warnings: Issue[] };
  io: { inputs: Port[]; outputs: Port[] };
}

export interface BridgeStatus {
  slot: number;
  name: string;
  seconds: number;
  packets_in: number;
  packets_out: number;
  lost: number;
  late: number;
  recovered: number;
  drift_ppm: number | null;
  latency_ms: number | null;
  underruns: number | null;
}

export interface EngineStatus {
  device: string;
  running: boolean;
  sample_rate: number;
  block: number;
  load: number;
  load_peak: number;
  late_blocks: number;
  input_starved: number;
  input_reserve?: number;
  blocks: number;
  clients: number;
  bridges?: BridgeStatus[];
  devices?: { role: string; name: string; label: string; connected: boolean; error: string | null; drift_ppm: number | null; latency_ms: number | null; underruns: number; overruns: number }[];
}

export const BUS_KIND_LABEL: Record<BusKind, string> = {
  broadcast: 'Transmissão',
  pa_return: 'Retorno PA',
  recording: 'Gravação',
  monitor: 'Fone',
  group: 'Grupo',
};
