import { describe, expect, it } from 'vitest';
import { channelColor, HEX_COLOR } from './channelColor';
import { tagColor } from './tags';

describe('cor do canal', () => {
  it('a cor própria vale mais que a da tag', () => {
    expect(channelColor({ color: '#112233', tags: ['Vocal'] })).toBe('#112233');
  });
  it('sem cor própria usa a da primeira tag', () => {
    expect(channelColor({ color: '', tags: ['Vocal', 'Banda'] })).toBe(tagColor('Vocal'));
  });
  it('sem cor e sem tag fica neutra', () => {
    expect(channelColor({})).toBe('var(--color-line-hi)');
  });
  it('cor inválida é ignorada', () => {
    expect(channelColor({ color: 'red', tags: ['Vocal'] })).toBe(tagColor('Vocal'));
    expect(HEX_COLOR.test('#a78bfa')).toBe(true);
    expect(HEX_COLOR.test('#a78bf')).toBe(false);
  });
});
