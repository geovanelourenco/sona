import type { ChannelConfig } from './types';
import { tagColor } from './tags';

export const HEX_COLOR = /^#[0-9a-fA-F]{6}$/;

/** Paleta oferecida no seletor de cor (a mesma das tags, no Lumoverso). */
export const COLOR_CHOICES = ['#a78bfa', '#72d6ff', '#fcd34d', '#4ade80', '#f9a8d4', '#fdba74', '#93c5fd', '#c4b5fd'];

/** Cor do canal: a própria, ou a da primeira tag, ou neutra. */
export function channelColor(ch: Pick<ChannelConfig, 'color' | 'tags'>): string {
  if (ch.color && HEX_COLOR.test(ch.color)) return ch.color;
  const t = ch.tags?.[0];
  return t ? tagColor(t) : 'var(--color-line-hi)';
}
