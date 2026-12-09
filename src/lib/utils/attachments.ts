/**
 * Attachment safety classification.
 *
 * Goal: spot files a user could double-click into trouble — native binaries,
 * scripts that auto-execute when opened, installer packages — plus archives
 * that commonly carry the above. The check is deliberately conservative
 * (extension + MIME type, no content sniffing): the cost of a false positive
 * is one extra click via Save As, while a false negative could detonate code.
 */

// Extensions that launch code when opened on at least one major OS.
// Stored without the leading dot, lowercased.
const EXECUTABLE_EXTENSIONS: ReadonlySet<string> = new Set([
  // Windows native + scripting hosts
  'exe', 'com', 'scr', 'pif', 'cpl', 'dll', 'sys', 'drv',
  'bat', 'cmd', 'ps1', 'ps2', 'psc1', 'psc2', 'psm1', 'psd1',
  'vbs', 'vbe', 'js', 'jse', 'wsf', 'wsh', 'hta', 'ws', 'wsc', 'sct',
  'msi', 'msp', 'mst', 'reg', 'inf', 'scf', 'lnk', 'url',
  'gadget', 'application', 'appref-ms',
  'chm', 'hlp', 'msc', 'xll', 'msix', 'msixbundle', 'appx', 'appxbundle', 'appinstaller',
  'rdp', 'wsb', 'msu', 'theme',
  // Disk images mount without the downloaded-file mark; HTML and SVG run script
  'vhd', 'vhdx', 'html', 'htm', 'xhtml', 'xht', 'mht', 'mhtml', 'svg',
  'py', 'pyw', 'pyz', 'pl', 'rb', 'jnlp', 'xbap', 'iqy', 'slk', 'one', 'onepkg',
  'settingcontent-ms', 'library-ms', 'searchconnector-ms', 'diagcab',
  'mdb', 'mde', 'accde', 'ade', 'adp', 'website', 'msh', 'msh1', 'msh2', 'mshxml', 'ins', 'isp', 'shs',
  // macOS
  'app', 'command', 'tool', 'pkg', 'dmg', 'mpkg',
  'scpt', 'scptd', 'workflow', 'action', 'osascript',
  // Linux / cross-Unix
  'sh', 'bash', 'csh', 'ksh', 'zsh', 'fish',
  'run', 'bin', 'out', 'deb', 'rpm', 'appimage',
  // Cross-platform runtimes that auto-execute on common setups
  'jar', 'class', 'apk', 'ipa',
  // Office macro-bearing documents
  'docm', 'dotm', 'xlsm', 'xltm', 'xlam', 'pptm', 'potm', 'ppam', 'sldm',
]);

// Archive extensions — they commonly carry the above and the user should
// inspect contents before extraction.
const ARCHIVE_EXTENSIONS: ReadonlySet<string> = new Set([
  'zip', '7z', 'rar', 'tar', 'gz', 'tgz', 'bz2', 'tbz2', 'xz', 'txz',
  'cab', 'iso', 'img', 'wim', 'arj', 'lzh', 'lha', 'z',
]);

// MIME types corresponding to the above. Some servers send accurate MIME and
// a sanitized filename, so MIME is a useful second signal.
const EXECUTABLE_MIME_TYPES: ReadonlySet<string> = new Set([
  'application/x-msdownload',
  'application/x-msdos-program',
  'application/x-ms-installer',
  'application/x-msi',
  'application/vnd.microsoft.portable-executable',
  'application/x-executable',
  'application/x-mach-binary',
  'application/x-elf',
  'application/x-sh',
  'application/x-shellscript',
  'application/x-bat',
  'application/x-bash',
  'application/x-csh',
  'application/x-perl',
  'application/x-python',
  'application/x-ruby',
  'application/x-php',
  'application/javascript',
  'application/x-javascript',
  'application/x-vbscript',
  'application/x-powershell',
  'application/java-archive',
  'application/vnd.android.package-archive',
  'application/vnd.apple.installer+xml',
  'application/x-apple-diskimage',
  'application/x-debian-package',
  'application/x-rpm',
  'application/x-iso9660-image',
]);

const ARCHIVE_MIME_TYPES: ReadonlySet<string> = new Set([
  'application/zip',
  'application/x-zip-compressed',
  'application/x-7z-compressed',
  'application/x-rar-compressed',
  'application/vnd.rar',
  'application/x-tar',
  'application/gzip',
  'application/x-gzip',
  'application/x-bzip',
  'application/x-bzip2',
  'application/x-xz',
  'application/x-compress',
  'application/x-compressed',
  'application/x-cab',
  'application/vnd.ms-cab-compressed',
]);

/**
 * Returns the lowercased extension (without dot) of `filename`, or '' when
 * none. Handles double extensions like `.tar.gz` by returning only the last
 * segment — callers wanting `.tar.gz` should string-match the filename.
 */
export function getExtension(filename: string): string {
  // Same normalisation as the Rust side: Windows drops trailing dots and
  // spaces, and `:` starts an alternate data stream.
  const base = (filename.split(/[\\/]/).pop() ?? '').split(':')[0];
  // A walk back rather than a regex trim, which is quadratic on a long run of spaces or dots.
  let end = base.length;
  while (end > 0 && (base[end - 1] === '.' || /\s/.test(base[end - 1]))) end--;
  const name = base.slice(0, end);
  const idx = name.lastIndexOf('.');
  if (idx < 0) return '';
  return name.slice(idx + 1).toLowerCase().trim();
}

/** True for native executables, installers, and auto-running scripts. */
export function isExecutableAttachment(filename: string, mimeType?: string): boolean {
  const ext = getExtension(filename);
  if (ext && EXECUTABLE_EXTENSIONS.has(ext)) return true;
  if (mimeType && EXECUTABLE_MIME_TYPES.has(mimeType.toLowerCase().split(';')[0].trim())) return true;
  return false;
}

/** True for archive containers (zip/7z/rar/tar/iso/etc.). */
export function isArchiveAttachment(filename: string, mimeType?: string): boolean {
  const ext = getExtension(filename);
  if (ext && ARCHIVE_EXTENSIONS.has(ext)) return true;
  // .tar.gz / .tar.bz2 land on the last segment alone — accept those via the
  // primary check above, no special case needed.
  if (mimeType && ARCHIVE_MIME_TYPES.has(mimeType.toLowerCase().split(';')[0].trim())) return true;
  return false;
}

/** The default of the editable blocked list: every executable and archive extension above. */
export const DEFAULT_BLOCKED_EXTENSIONS: readonly string[] = [...EXECUTABLE_EXTENSIONS, ...ARCHIVE_EXTENSIONS];

/**
 * Force Save As (no Open) when an attachment could execute code. A name with an extension is judged by the
 * blocked list in force (`blocked`, the user's edited list); a name without one by its MIME type.
 */
export function shouldForceSaveAs(filename: string, mimeType?: string, blocked: readonly string[] = DEFAULT_BLOCKED_EXTENSIONS): boolean {
  const ext = getExtension(filename);
  if (ext) return blocked.includes(ext);
  return isExecutableAttachment(filename, mimeType) || isArchiveAttachment(filename, mimeType);
}

// Calendar invitations — the app previews these itself (see InvitePreview),
// since a desktop with no .ics handler otherwise leaves the user stuck.
const CALENDAR_EXTENSIONS: ReadonlySet<string> = new Set(['ics', 'ical', 'ifb', 'icalendar', 'vcs']);

const CALENDAR_MIME_TYPES: ReadonlySet<string> = new Set([
  'text/calendar',
  'application/ics',
  'text/x-vcalendar',
  'application/hbs-vcs',
]);

/** True for iCalendar invitations (.ics and friends). */
export function isCalendarAttachment(filename: string, mimeType?: string): boolean {
  const ext = getExtension(filename);
  if (ext && CALENDAR_EXTENSIONS.has(ext)) return true;
  if (mimeType && CALENDAR_MIME_TYPES.has(mimeType.toLowerCase().split(';')[0].trim())) return true;
  return false;
}
