import type { BridgeStatus } from './types';

export interface Verdict {
  level: 'ok' | 'warn' | 'bad' | 'idle';
  text: string;
}

/** Fila de jitter por perfil, em ms (espelho de sona_net::NET_PROFILES). */
export const NET_PROFILES = [
  { label: 'Cabo', hint: 'Ethernet na mesma rede', start: 12, max: 80 },
  { label: 'Wi-Fi bom', hint: 'Wi-Fi 5 GHz perto do roteador', start: 30, max: 120 },
  { label: 'Wi-Fi instável', hint: 'Sinal fraco ou rede cheia', start: 60, max: 200 },
];

/** Latência estimada de um bridge até a mesa (conta, não medição): fila + pacote de 2,5 ms + bloco. */
export const estimateMs = (queueMs: number, blockMs: number) => queueMs + 2.5 + blockMs;

/** Veredito em linguagem de operador, a partir dos contadores dos bridges ligados. */
export function netVerdict(bridges: BridgeStatus[], redundancy: boolean): Verdict {
  if (bridges.length === 0) return { level: 'idle', text: 'Nenhum bridge ligado: sem o que avaliar.' };
  const lost = bridges.reduce((a, b) => a + b.lost, 0);
  const recovered = bridges.reduce((a, b) => a + b.recovered, 0);
  const late = bridges.reduce((a, b) => a + b.late, 0);
  const under = bridges.reduce((a, b) => a + (b.underruns ?? 0), 0);
  const packets = bridges.reduce((a, b) => a + b.packets_in, 0) || 1;
  const lossPct = (lost / (packets + lost)) * 100;
  if (lost === 0 && late === 0 && under === 0) {
    return { level: 'ok', text: recovered > 0 ? `Rede boa: ${recovered} perdas já foram recuperadas pela proteção.` : 'Rede boa: nenhuma perda nem falha da fila.' };
  }
  if (lost > 0 && !redundancy) {
    return { level: lossPct > 1 ? 'bad' : 'warn', text: `Perdas de pacotes (${lossPct.toFixed(2)} %). Ligue a proteção contra perda ou, no Wi-Fi, use o perfil mais protegido.` };
  }
  if (lost > 0) {
    return { level: 'bad', text: `Perdas seguidas que a proteção não cobre (${lossPct.toFixed(2)} %): a rede está ruim. Troque para cabo ou suba o perfil.` };
  }
  if (under > 0) return { level: 'warn', text: 'A fila esvaziou algumas vezes: o jitter da rede passa do que o perfil absorve. Suba o perfil (mais atraso, mais estabilidade).' };
  return { level: 'warn', text: 'Pacotes chegando fora de ordem ou atrasados. Se o som falhar, suba o perfil.' };
}
