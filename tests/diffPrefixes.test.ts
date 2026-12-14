import { describe, expect, test } from 'bun:test';
import { parseUnifiedDiff } from '../src/lib/diff';

describe('parseUnifiedDiff path prefixes', () => {
  test('strips git mnemonic prefixes (diff.mnemonicPrefix=true)', () => {
    const raw = [
      'diff --git c/src/a.ts w/src/a.ts',
      'index 1111111..2222222 100644',
      '--- c/src/a.ts',
      '+++ w/src/a.ts',
      '@@ -1,1 +1,2 @@',
      ' const a = 1;',
      '+const b = 2;',
      ''
    ].join('\n');
    const [file] = parseUnifiedDiff(raw, [{ path: 'src/a.ts', status: 'M', additions: 1, deletions: 0 }]);
    expect(file.newPath).toBe('src/a.ts');
    expect(file.oldPath).toBe('src/a.ts');
    expect(file.hunks).toHaveLength(1);
  });

  test('still strips default a/ b/ prefixes', () => {
    const raw = ['diff --git a/x.ts b/x.ts', '--- a/x.ts', '+++ b/x.ts', '@@ -1 +1 @@', '-x', '+y', ''].join('\n');
    const [file] = parseUnifiedDiff(raw);
    expect(file.newPath).toBe('x.ts');
    expect(file.additions).toBe(1);
    expect(file.deletions).toBe(1);
  });
});
