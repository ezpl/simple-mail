/**
 * How the reading pane judges an authentication summary ("spf=pass dkim=none dmarc=none"), which
 * holds only the receiving server's results.
 * - 'warning': SPF, DKIM or DMARC failed (fail, softfail, permerror).
 * - 'unverified': the receiving server checked and neither SPF nor DKIM passed.
 * - '': nothing to show — all is well, or the receiving server reported nothing.
 */
export function authVerdict(summary: string | undefined): 'warning' | 'unverified' | '' {
  if (!summary?.trim()) return '';
  const results = new Map(summary.trim().split(/\s+/).map((part) => part.split('=') as [string, string]));
  if ([...results.values()].some((r) => r === 'fail' || r === 'softfail' || r === 'permerror')) return 'warning';
  if (results.get('spf') !== 'pass' && results.get('dkim') !== 'pass') return 'unverified';
  return '';
}
