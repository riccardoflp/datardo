import { describe, expect, it } from 'vitest';
import { browseHistory, notBrowsing, type HistoryBrowsing } from '../../../src/features/console/history';

describe('console.history', () => {
  it('after GET a, GET b, GET c: Up, Up shows GET b; Down shows GET c; Down again shows the empty input', () => {
    const history = ['GET a', 'GET b', 'GET c'];
    let browsing: HistoryBrowsing = notBrowsing;
    let line = '';
    for (const direction of ['older', 'older'] as const) {
      ({ browsing, line } = browseHistory(history, browsing, line, direction));
    }
    expect(line).toBe('GET b');
    ({ browsing, line } = browseHistory(history, browsing, line, 'newer'));
    expect(line).toBe('GET c');
    ({ browsing, line } = browseHistory(history, browsing, line, 'newer'));
    expect(line).toBe('');
    expect(browsing).toEqual(notBrowsing);
  });

  it('with GET x typed and not run, Up then Down shows GET x again', () => {
    const up = browseHistory(['GET a'], notBrowsing, 'GET x', 'older');
    expect(up.line).toBe('GET a');
    expect(browseHistory(['GET a'], up.browsing, up.line, 'newer').line).toBe('GET x');
  });

  it('keeps the history of each connection apart: the history is the input, per connection', () => {
    const local = ['GET local'];
    expect(browseHistory([], notBrowsing, '', 'older').line).toBe('');
    expect(browseHistory(local, notBrowsing, '', 'older').line).toBe('GET local');
  });
});
