import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { isTheme, THEMES } from './uiPrefs';

const root = join(__dirname, '..');
const css = readFileSync(join(root, 'index.css'), 'utf8');

/** Variáveis `--color-*` declaradas no bloco (ou no @theme, para Violeta). */
function vars(block: string): Record<string, string> {
  return Object.fromEntries([...block.matchAll(/--color-([a-z0-9-]+):\s*(#[0-9a-fA-F]{6})/g)].map((m) => [m[1], m[2].toLowerCase()]));
}
function blockOf(sel: string): string {
  const i = css.indexOf(sel);
  expect(i, `bloco ${sel} no index.css`).toBeGreaterThan(-1);
  return css.slice(css.indexOf('{', i), css.indexOf('}', i));
}
const violeta = vars(blockOf('@theme'));
const themes = { violeta, grafite: vars(blockOf("[data-theme='grafite']")), carvao: vars(blockOf("[data-theme='carvao']")) };

function lum(hex: string) {
  const c = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
}
const contrast = (a: string, b: string) => {
  const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
};

describe('temas', () => {
  it('aceita só os três temas do design system', () => {
    expect(THEMES.map((t) => t.id)).toEqual(['violeta', 'grafite', 'carvao']);
    expect(isTheme('grafite')).toBe(true);
    expect(isTheme('claro')).toBe(false);
  });

  it('o bloco data-theme="violeta" repete exatamente os valores de @theme', () => {
    const bloco = vars(blockOf("[data-theme='violeta']"));
    for (const [k, v] of Object.entries(bloco)) expect(violeta[k], `--color-${k}`).toBe(v);
    expect(Object.keys(bloco).sort()).toEqual(Object.keys(themes.grafite).sort());
  });

  it('Grafite e Carvão sobrepõem as mesmas variáveis e nenhuma de estado', () => {
    const keys = Object.keys(themes.grafite).sort();
    expect(Object.keys(themes.carvao).sort()).toEqual(keys);
    for (const k of keys) expect(violeta[k], `--color-${k} existe em @theme`).toBeDefined();
    for (const estado of ['ok', 'ok-light', 'warn', 'warn-light', 'live', 'live-light', 'live-strong', 'cyan']) expect(keys).not.toContain(estado);
  });

  it('texto branco sobre accent-strong passa de 4,5:1 em cada tema', () => {
    for (const [nome, t] of Object.entries(themes)) {
      const strong = t['accent-strong'] ?? violeta['accent-strong'];
      expect(contrast('#ffffff', strong), nome).toBeGreaterThanOrEqual(4.5);
    }
    expect(contrast('#ffffff', violeta['live-strong'])).toBeGreaterThanOrEqual(4.5);
  });

  it('nenhum arquivo escreve a cor do tema Violeta fora dos tokens', () => {
    const proibido = /124,\s*92,\s*255|#7c5cff|#7455f5|#5b3be0/i;
    const achados: string[] = [];
    const varre = (dir: string) => {
      for (const f of readdirSync(dir)) {
        const p = join(dir, f);
        if (statSync(p).isDirectory()) varre(p);
        else if (/\.(tsx?|css)$/.test(f) && !f.endsWith('.test.ts')) {
          const linhas = readFileSync(p, 'utf8').split('\n');
          linhas.forEach((l, i) => {
            if (proibido.test(l) && !(f === 'index.css' && l.includes('--color-accent:'))) achados.push(`${p}:${i + 1}`);
          });
        }
      }
    };
    varre(root);
    expect(achados).toEqual([]);
  });
});
