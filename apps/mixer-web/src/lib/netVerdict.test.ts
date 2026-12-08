import { describe, expect, it } from 'vitest';
import { estimateMs, netVerdict } from './netVerdict';
import type { BridgeStatus } from './types';

const b = (o: Partial<BridgeStatus> = {}): BridgeStatus => ({ slot: 0, name: 'OBS', seconds: 10, packets_in: 10000, packets_out: 10000, lost: 0, late: 0, recovered: 0, drift_ppm: 0, latency_ms: 12, underruns: 0, ...o });

describe('veredito da rede', () => {
  it('sem bridge não avalia', () => expect(netVerdict([], false).level).toBe('idle'));
  it('sem problema é boa', () => expect(netVerdict([b()], false).level).toBe('ok'));
  it('perda sem proteção manda ligar a proteção', () => {
    const v = netVerdict([b({ lost: 20 })], false);
    expect(v.level).toBe('warn');
    expect(v.text).toMatch(/proteção/);
  });
  it('perda alta é ruim', () => expect(netVerdict([b({ lost: 500 })], false).level).toBe('bad'));
  it('perda com proteção ligada é rede ruim', () => expect(netVerdict([b({ lost: 5 })], true).level).toBe('bad'));
  it('só recuperadas continua boa', () => expect(netVerdict([b({ recovered: 8 })], true).level).toBe('ok'));
  it('fila esvaziando pede perfil maior', () => expect(netVerdict([b({ underruns: 3 })], false).text).toMatch(/perfil/));
  it('estimativa soma fila, pacote e bloco', () => expect(estimateMs(12, 5.3)).toBeCloseTo(19.8, 1));
});
