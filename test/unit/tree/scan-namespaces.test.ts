import { describe, expect, it } from 'vitest';
import {
  afterPage,
  cancelled,
  freshScan,
  keysOfRun,
  loadingMore,
  loadMore,
  scanningAfter,
  scanStopped,
  type ScanPage,
} from '../../../src/features/tree/scan-namespaces';
import { bytes } from './context';

function page(cursor: string, count: number, from = 0): ScanPage {
  return { cursor, keys: bytes(...Array.from({ length: count }, (_, index) => `k:${String(from + index)}`)) };
}

describe('tree.scan-namespaces', () => {
  it('the scan stops after the call that brings the keys returned to 10,000, or when the cursor is 0', () => {
    let scan = freshScan;
    for (let call = 0; call < 9; call += 1) {
      scan = afterPage(scan, page(String(call + 1), 1000, call * 1000));
      expect(scan.ended).toBeUndefined();
    }
    scan = afterPage(scan, page('77', 1000, 9000));
    expect(scan.ended).toBe('paused');
    expect(scan.returned).toBe(keysOfRun);
  });

  it('a database of 3,500 keys is scanned to the end, and offers no Load more', () => {
    let scan = freshScan;
    scan = afterPage(scan, page('5', 1000));
    scan = afterPage(scan, page('9', 1000, 1000));
    scan = afterPage(scan, page('0', 1500, 2000));
    expect(scan.ended).toBe('whole');
    expect(scan.keys).toHaveLength(3500);
    expect(loadMore(scan)).toBe(scan);
  });

  it('Load more goes on from the cursor kept for 10,000 more keys; a key returned twice is counted once', () => {
    const paused = { ...afterPage(freshScan, page('42', 10_000)), ended: 'paused' as const };
    const more = loadMore(paused);
    expect(more.returned).toBe(0);
    expect(more.cursor).toBe('42');
    const after = afterPage(more, page('0', 10, 9995));
    expect(after.keys).toHaveLength(10_005);
    expect(after.ended).toBe('whole');
  });

  it('cancelled, the keys seen so far are kept and Load more is offered', () => {
    const scan = cancelled(afterPage(freshScan, page('8', 300)));
    expect(scan.keys).toHaveLength(300);
    expect(scan.ended).toBe('paused');
  });

  it('the island keeps scanning while the run goes on, Load more scans again, and a stop keeps what was seen', () => {
    const scanning = { scan: freshScan, scanning: { since: 100 } };
    const going = scanningAfter(scanning, page('7', 3));
    expect([going.scan.keys.length, going.scanning]).toEqual([3, { since: 100 }]);
    expect(scanningAfter(going, page('0', 2, 3))).toEqual({ scan: afterPage(going.scan, page('0', 2, 3)) });
    const stopped = scanStopped(going, 'BUSY Redis is busy running a script');
    expect(stopped).toEqual({
      scan: { ...going.scan, ended: 'paused' },
      failed: 'BUSY Redis is busy running a script',
    });
    expect(scanStopped(going)).toEqual({ scan: { ...going.scan, ended: 'paused' } });
    const more = loadingMore(stopped, 200);
    expect([more.scan.keys.length, more.scan.cursor, more.scan.ended, more.scanning]).toEqual([
      3,
      '7',
      undefined,
      { since: 200 },
    ]);
    expect(loadingMore(undefined, 300)).toEqual({ scan: { ...freshScan, returned: 0 }, scanning: { since: 300 } });
  });
});
