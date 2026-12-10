<script lang="ts">
  // The message editor shared by the full composer and the chat view's reply box: the
  // formatted body, its toolbar, links, quotes, code, pasted pictures and pasted HTML.
  // `full` is the composer's layout; `compact` is the reply box, whose toolbar shows only
  // in formatted mode. In plain mode anything that needs formatting asks for it first
  // through onFormatted, then goes ahead.
  import type { Snippet } from 'svelte';
  import { t } from '$lib/i18n/index.svelte';
  import { escapeHtml } from '$lib/sanitizeHtml';
  import { hasFormatting, htmlToPlainText, sanitizePastedHtml } from '$lib/richText';
  import { LANGUAGES, PLAIN, canFormat, detectLanguage, formatCode, highlightCode } from '$lib/codeBlocks';

  interface Props {
    html: string;
    variant?: 'full' | 'compact';
    /** Show the formatting toolbar (always shown in the full layout). */
    toolbar?: boolean;
    /** Plain mode: pasted formatting, pictures and Ctrl+B/I/U call onFormatted first. */
    plain?: boolean;
    placeholder?: string;
    ariaLabel?: string;
    onFormatted?: () => void;
    onkeydown?: (e: KeyboardEvent) => void;
    /** After the link button in the full layout (the composer's attach button). */
    toolbarExtra?: Snippet;
    /** At the right end of the compact toolbar (the reply box's discard button). */
    toolbarEnd?: Snippet;
    /** Between the toolbar and the body in the full layout (the composer's attachments). */
    between?: Snippet;
  }

  let { html = $bindable(''), variant = 'full', toolbar = true, plain = false, placeholder = '', ariaLabel = '', onFormatted, onkeydown, toolbarExtra, toolbarEnd, between }: Props = $props();

  let editorEl: HTMLDivElement | undefined = $state();
  let savedSelection: Range | null = null;
  const compact = $derived(variant === 'compact');
  const showToolbar = $derived(!compact || toolbar);

  export function focus() { editorEl?.focus(); }
  export function element(): HTMLDivElement | undefined { return editorEl; }

  // Inline styles travel with the sent HTML, so other mail apps show quotes and code the same way.
  const QUOTE_STYLE = 'margin:4px 0;padding-left:12px;border-left:3px solid #c8c8c8;color:#555555;';
  const PRE_STYLE = 'margin:4px 0;padding:8px 10px;background:#f6f8fa;border:1px solid #e1e4e8;border-radius:4px;font-family:Consolas,Menlo,monospace;font-size:13px;white-space:pre-wrap;';
  const CODE_STYLE = 'padding:1px 4px;background:#f3f3f3;border-radius:3px;font-family:Consolas,Menlo,monospace;font-size:0.92em;';
  const COLOURS = ['#d13438', '#ca5010', '#498205', '#0078d4', '#8764b8', '#69797e'];
  const SIZES = [['compose.sizeSmall', '2'], ['compose.sizeNormal', '3'], ['compose.sizeLarge', '5']] as const;
  const EMOJI_GROUPS = [
    { key: 'compose.emojiSmileys', emojis: ['😊','😂','🤣','😍','😘','🥰','😎','🤔','😅','😢','😭','🥺','😤','🤗','🤩','😴','🙄','😏','😬','🫡'] },
    { key: 'compose.emojiGestures', emojis: ['👍','👎','👋','🤝','🙏','👏','💪','✌️','🤞','👀','🫶','🤙','👊','✋','🖐️','🤘'] },
    { key: 'compose.emojiHearts', emojis: ['❤️','🧡','💛','💚','💙','💜','🖤','🤍','💔','❣️','💕','💖','💗','💝','💘','💞'] },
    { key: 'compose.emojiObjects', emojis: ['📎','📌','📁','📧','📅','🔗','💡','🔔','⭐','🎉','🎁','🏆','🔥','✅','❌','⚡','💬','📝','📊','🗂️'] },
    { key: 'compose.emojiArrows', emojis: ['➡️','⬅️','⬆️','⬇️','↩️','↪️','🔄','🔀','▶️','⏸️','⏹️','⏩','⏪','🔁'] },
  ];

  // The body is written only when it differs, so typing never moves the caret.
  $effect(() => {
    if (editorEl && editorEl.innerHTML !== html) {
      editorEl.innerHTML = html;
      refreshBlocks();
    }
  });

  // Toolbar actions need the selection the editor last had, after focus has moved to a button or field.
  // A code block is coloured when the caret leaves it, so typing inside never moves the caret.
  let activePre: HTMLElement | null = null;
  $effect(() => {
    function onSelectionChange() {
      const sel = window.getSelection();
      if (!sel || sel.rangeCount === 0 || !editorEl?.contains(sel.anchorNode)) return;
      savedSelection = sel.getRangeAt(0).cloneRange();
      const pre = closestIn(sel.anchorNode, 'pre');
      if (pre !== activePre) leavePre(pre);
    }
    document.addEventListener('selectionchange', onSelectionChange);
    return () => document.removeEventListener('selectionchange', onSelectionChange);
  });

  function leavePre(next: HTMLElement | null) {
    const left = activePre;
    activePre = next;
    if (left && editorEl?.contains(left)) void colourBlock(left);
  }

  // Each code block carries its language label and format button, placed over its top right corner.
  let blocks = $state<{ el: HTMLElement; lang: string; top: number; right: number }[]>([]);
  let wrapEl: HTMLDivElement | undefined = $state();
  let blockMessage = $state<{ el: HTMLElement; text: string } | null>(null);

  function refreshBlocks() {
    const body = editorEl;
    if (!body || !wrapEl) { blocks = []; return; }
    const pres = Array.from(body.querySelectorAll('pre'));
    if (pres.length === 0 && blocks.length === 0) return;
    const top0 = body.offsetTop - body.scrollTop;
    const width = wrapEl.clientWidth;
    blocks = pres
      .map((el) => ({ el, lang: el.dataset.lang || PLAIN, top: top0 + el.offsetTop, right: width - (body.offsetLeft + el.offsetLeft + el.offsetWidth) }))
      .filter((b) => b.top >= body.offsetTop - 8 && b.top <= body.offsetTop + body.clientHeight - 12);
  }

  $effect(() => {
    if (!editorEl) return;
    const ro = new ResizeObserver(refreshBlocks);
    ro.observe(editorEl);
    return () => ro.disconnect();
  });

  /** The code and language each block was last coloured for, so an unchanged block is left alone. */
  const colouredFor = new WeakMap<HTMLElement, string>();

  /** Detect (unless chosen by hand) and colour a code block. With the caret inside, only the label follows.
   *  The colouring goes through the editing commands as one step, so Ctrl+Z brings the code back. */
  async function colourBlock(pre: HTMLElement, force = false) {
    const code = htmlToPlainText(pre.innerHTML);
    const lang = pre.dataset.langSet ? (pre.dataset.lang || PLAIN) : await detectLanguage(code);
    const coloured = (await highlightCode(code, lang)).replace(/\n/g, '<br>');
    if (!editorEl?.contains(pre)) return;
    pre.dataset.lang = lang;
    const key = `${lang}\n${code}`;
    if (colouredFor.get(pre) !== key && (force || closestIn(caretRange()?.startContainer, 'pre') !== pre)) {
      const sel = window.getSelection();
      const back = sel?.rangeCount ? sel.getRangeAt(0).cloneRange() : null;
      editorEl.focus();
      const r = document.createRange();
      r.selectNodeContents(pre);
      sel?.removeAllRanges();
      sel?.addRange(r);
      document.execCommand('insertHTML', false, coloured || '<br>');
      if (back) { sel?.removeAllRanges(); sel?.addRange(back); }
      colouredFor.set(pre, key);
    }
    sync();
  }

  function setLanguage(pre: HTMLElement, lang: string) {
    pre.dataset.lang = lang;
    pre.dataset.langSet = '1';
    void colourBlock(pre, true);
  }

  function flash(pre: HTMLElement, text: string) {
    blockMessage = { el: pre, text };
    setTimeout(() => { if (blockMessage?.el === pre && blockMessage.text === text) blockMessage = null; }, 3000);
  }

  /** Reformat a block's code as one editing step, so Ctrl+Z brings the original back. */
  async function formatBlockCode(pre: HTMLElement) {
    const lang = pre.dataset.lang || PLAIN;
    if (!canFormat(lang)) { flash(pre, t('compose.formatUnavailable')); return; }
    const code = htmlToPlainText(pre.innerHTML);
    let formatted: string;
    try {
      formatted = await formatCode(code, lang);
    } catch {
      flash(pre, t('compose.formatFailed'));
      return;
    }
    if (formatted === code || !editorEl?.contains(pre)) return;
    const coloured = (await highlightCode(formatted, lang)).replace(/\n/g, '<br>');
    editorEl.focus();
    const r = document.createRange();
    r.selectNodeContents(pre);
    const sel = window.getSelection();
    sel?.removeAllRanges();
    sel?.addRange(r);
    document.execCommand('insertHTML', false, coloured);
    sync();
  }

  function sync() {
    if (editorEl) html = editorEl.innerHTML;
    refreshBlocks();
  }

  /** Focus the body with the last selection back in place. */
  function focusWithSelection() {
    const range = savedSelection?.cloneRange() ?? null;
    editorEl?.focus();
    if (range) {
      const sel = window.getSelection();
      sel?.removeAllRanges();
      sel?.addRange(range);
    }
  }

  function exec(command: string, value?: string, css = false) {
    if (plain) onFormatted?.();
    focusWithSelection();
    if (css) document.execCommand('styleWithCSS', false, 'true');
    document.execCommand(command, false, value);
    if (css) document.execCommand('styleWithCSS', false, 'false');
    sync();
  }

  function caretRange(): Range | null {
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0) return null;
    const r = sel.getRangeAt(0);
    return editorEl?.contains(r.startContainer) ? r : null;
  }

  function closestIn(node: Node | null | undefined, selector: string): HTMLElement | null {
    const el = node instanceof Element ? node : node?.parentElement;
    const found = el?.closest(selector) as HTMLElement | null | undefined;
    return found && found !== editorEl && editorEl?.contains(found) ? found : null;
  }

  function placeCaret(node: Node, offset = 0) {
    const r = document.createRange();
    r.setStart(node, offset);
    r.collapse(true);
    const sel = window.getSelection();
    sel?.removeAllRanges();
    sel?.addRange(r);
  }

  function atEndOf(el: HTMLElement, r: Range): boolean {
    const after = document.createRange();
    after.setStart(r.endContainer, r.endOffset);
    after.setEnd(el, el.childNodes.length);
    return after.toString() === '' && !after.cloneContents().querySelector('img');
  }

  /** A fresh empty line after `el`, with the caret on it. */
  function exitAfter(el: HTMLElement) {
    const line = document.createElement('div');
    line.appendChild(document.createElement('br'));
    el.after(line);
    placeCaret(line, 0);
    sync();
  }

  function dropTrailingBreaks(el: HTMLElement) {
    while (el.lastChild && (el.lastChild.nodeName === 'BR' || (el.lastChild.nodeType === Node.TEXT_NODE && !el.lastChild.textContent?.replace(/\n/g, '')))) {
      el.lastChild.remove();
    }
  }

  // ── Quote ──
  function toggleQuote() {
    if (plain) onFormatted?.();
    focusWithSelection();
    const r = caretRange();
    if (!r) return;
    const quote = closestIn(r.commonAncestorContainer, 'blockquote');
    if (quote) {
      const line = document.createElement('div');
      line.append(...Array.from(quote.childNodes));
      quote.replaceWith(line);
    } else {
      document.execCommand('formatBlock', false, 'blockquote');
      closestIn(caretRange()?.startContainer, 'blockquote')?.setAttribute('style', QUOTE_STYLE);
    }
    sync();
  }

  // ── Code ──
  function sameBlock(r: Range): boolean {
    const block = (n: Node) => (n instanceof Element ? n : n.parentElement)?.closest('div,p,li,blockquote,pre,h1,h2,h3,h4,h5,h6,td');
    return block(r.startContainer) === block(r.endContainer);
  }

  function toggleCode() {
    if (plain) onFormatted?.();
    focusWithSelection();
    const r = caretRange();
    if (!r) return;
    const pre = closestIn(r.commonAncestorContainer, 'pre');
    if (pre) {
      const lines = htmlToPlainText(pre.innerHTML).split('\n');
      const frag = document.createDocumentFragment();
      for (const text of lines) {
        const line = document.createElement('div');
        if (text) line.textContent = text; else line.appendChild(document.createElement('br'));
        frag.append(line);
      }
      pre.replaceWith(frag);
      sync();
      return;
    }
    const code = closestIn(r.commonAncestorContainer, 'code');
    if (code) {
      code.replaceWith(...Array.from(code.childNodes));
      sync();
      return;
    }
    const text = r.toString();
    if (!r.collapsed && !text.includes('\n') && sameBlock(r)) {
      document.execCommand('insertHTML', false, `<code style="${CODE_STYLE}">${escapeHtml(text)}</code>`);
    } else {
      document.execCommand('formatBlock', false, 'pre');
      const block = closestIn(caretRange()?.startContainer, 'pre');
      if (block) {
        block.setAttribute('style', PRE_STYLE);
        activePre = block;
        void colourBlock(block);
      }
    }
    sync();
  }

  // ── Keys ──
  let enterEndedPre: HTMLElement | null = null;

  function handleKeydown(e: KeyboardEvent) {
    onkeydown?.(e);
    if (e.defaultPrevented) return;
    const mod = e.ctrlKey || e.metaKey;
    const lastPre = enterEndedPre;
    enterEndedPre = null;

    if (mod && !e.shiftKey && !e.altKey && plain && ['b', 'i', 'u'].includes(e.key.toLowerCase())) {
      onFormatted?.();   // the browser applies the format itself
      return;
    }
    if (mod && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      openLink();
      return;
    }
    const r = caretRange();
    if (!r) return;

    // Shift+Alt+F or Ctrl+Alt+F formats the code block. Matched on the physical key: with Shift or
    // AltGr (Ctrl+Alt on Norwegian and other layouts) the key's character is not "f".
    if (e.code === 'KeyF' && e.altKey && e.shiftKey !== mod) {
      const pre = closestIn(r.startContainer, 'pre');
      if (pre) {
        e.preventDefault();
        e.stopPropagation();
        void formatBlockCode(pre);
        return;
      }
    }

    if (e.key === 'Enter' && !mod && !e.shiftKey && !e.altKey) {
      const pre = closestIn(r.startContainer, 'pre');
      if (pre) {
        e.preventDefault();
        const atEnd = r.collapsed && atEndOf(pre, r);
        if (atEnd && lastPre === pre) {
          // A second Enter on an empty last line leaves the code block.
          dropTrailingBreaks(pre);
          exitAfter(pre);
          return;
        }
        document.execCommand('insertLineBreak');
        enterEndedPre = atEnd ? pre : null;
        sync();
        return;
      }
      const quote = closestIn(r.startContainer, 'blockquote');
      if (quote && r.collapsed && atEndOf(quote, r) && emptyLineAtCaret(quote, r)) {
        // Enter on an empty last line leaves the quote.
        e.preventDefault();
        removeCaretLine(quote, r);
        if (!quote.textContent?.trim() && !quote.querySelector('img')) {
          const line = document.createElement('div');
          line.appendChild(document.createElement('br'));
          quote.replaceWith(line);
          placeCaret(line, 0);
          sync();
        } else exitAfter(quote);
      }
      return;
    }

    if (e.key === 'ArrowDown' && !mod && !e.shiftKey) {
      const block = closestIn(r.startContainer, 'pre') ?? closestIn(r.startContainer, 'blockquote');
      if (block && r.collapsed && atEndOf(block, r) && !block.nextSibling) {
        e.preventDefault();
        exitAfter(block);
      }
    }
  }

  /** The child of `quote` holding the caret, or null when the caret sits directly in the quote. */
  function caretLine(quote: HTMLElement, r: Range): Node | null {
    let node: Node | null = r.startContainer;
    while (node && node.parentNode !== quote) node = node.parentNode;
    return node && node !== quote ? node : null;
  }

  function emptyLineAtCaret(quote: HTMLElement, r: Range): boolean {
    const line = caretLine(quote, r);
    if (line) return !(line.textContent ?? '').trim() && !(line instanceof Element && line.querySelector('img'));
    if (r.startContainer !== quote) return false;
    const before = quote.childNodes[r.startOffset - 1];
    return !before || before.nodeName === 'BR';
  }

  function removeCaretLine(quote: HTMLElement, r: Range) {
    const line = caretLine(quote, r);
    if (line) { line.parentNode?.removeChild(line); return; }
    const before = quote.childNodes[r.startOffset - 1];
    if (before?.nodeName === 'BR') quote.removeChild(before);
  }

  // ── Paste ──
  const LINK_RE = /^(https?:\/\/|mailto:)\S+$/i;

  function handlePaste(e: ClipboardEvent) {
    const data = e.clipboardData;
    const pastedHtml = data?.getData('text/html') ?? '';
    const text = data?.getData('text/plain') ?? '';
    const image = [...(data?.files ?? [])].find((f) => f.type.startsWith('image/'));
    const r = caretRange();

    // Inside a code block only the text goes in; the block colours it when the caret leaves.
    if (r && closestIn(r.startContainer, 'pre')) {
      e.preventDefault();
      document.execCommand('insertText', false, text);
      sync();
      return;
    }

    // An address pasted over selected text links that text.
    if (r && !r.collapsed && LINK_RE.test(text.trim())) {
      e.preventDefault();
      if (plain) onFormatted?.();
      document.execCommand('createLink', false, text.trim());
      sync();
      return;
    }
    if (!pastedHtml && image) {
      // A copied picture (a screenshot, say) goes into the text where it was pasted.
      e.preventDefault();
      if (plain) onFormatted?.();
      const reader = new FileReader();
      reader.onload = () => {
        document.execCommand('insertHTML', false, `<img src="${reader.result}" alt="" style="max-width:100%">`);
        sync();
      };
      reader.readAsDataURL(image);
      return;
    }
    if (!pastedHtml) return; // plain text: the default paste is already clean
    e.preventDefault();
    const clean = sanitizePastedHtml(pastedHtml);
    if (plain && !hasFormatting(clean)) {
      document.execCommand('insertText', false, text);
    } else {
      if (plain) onFormatted?.();
      document.execCommand('insertHTML', false, clean);
    }
    sync();
  }

  // ── Menus and popovers, placed beside the button or selection that opened them ──
  let menu = $state<'colour' | 'size' | null>(null);
  let menuStyle = $state('');

  function placeNear(rect: DOMRect, width: number, height: number): string {
    const left = Math.max(8, Math.min(rect.left, window.innerWidth - width - 8));
    const below = window.innerHeight - rect.bottom;
    return below >= height + 8 || below >= rect.top
      ? `position:fixed; top:${rect.bottom + 4}px; left:${left}px;`
      : `position:fixed; bottom:${window.innerHeight - rect.top + 4}px; left:${left}px;`;
  }

  function openMenu(which: 'colour' | 'size', e: MouseEvent) {
    if (menu === which) { menu = null; return; }
    menuStyle = placeNear((e.currentTarget as HTMLElement).getBoundingClientRect(), 180, 160);
    menu = which;
  }

  // Emoji
  let showEmojiPicker = $state(false);
  let emojiPickerStyle = $state('');

  function openEmoji(anchor: HTMLElement) {
    menu = null;
    emojiPickerStyle = placeNear(anchor.getBoundingClientRect(), 320, 340);
    showEmojiPicker = true;
  }

  function insertEmoji(emoji: string) {
    showEmojiPicker = false;
    focusWithSelection();
    document.execCommand('insertText', false, emoji);
    sync();
  }

  // Link
  let linkOpen = $state(false);
  let linkText = $state('');
  let linkHref = $state('');
  let linkError = $state('');
  let linkStyle = $state('');
  let linkAnchor: HTMLAnchorElement | null = $state(null);
  let linkTextEl: HTMLInputElement | undefined = $state();
  let linkHrefEl: HTMLInputElement | undefined = $state();

  function openLink() {
    menu = null;
    const r = caretRange() ?? savedSelection;
    linkAnchor = r ? (closestIn(r.commonAncestorContainer, 'a') as HTMLAnchorElement | null) : null;
    linkText = linkAnchor ? (linkAnchor.textContent ?? '') : (r?.toString() ?? '');
    linkHref = linkAnchor?.getAttribute('href') ?? '';
    linkError = '';
    const rect = r && r.getBoundingClientRect().height > 0 ? r.getBoundingClientRect() : editorEl?.getBoundingClientRect();
    if (rect) linkStyle = placeNear(rect, 300, 170);
    linkOpen = true;
    requestAnimationFrame(() => (linkText ? linkHrefEl : linkTextEl)?.focus());
  }

  /** The address as a link may carry it: http, https or mailto only; a bare domain or address is completed. */
  function linkAddress(raw: string): string | null {
    const v = raw.trim();
    if (LINK_RE.test(v)) return v;
    if (/^[^\s@/]+@[^\s@/]+\.[a-z]{2,}$/i.test(v)) return `mailto:${v}`;
    if (/^[\w-]+(\.[\w-]+)+(\/\S*)?$/i.test(v)) return `https://${v}`;
    return null;
  }

  function applyLink() {
    const href = linkAddress(linkHref);
    if (!href) { linkError = t('compose.linkInvalid'); return; }
    const text = linkText.trim() || href.replace(/^mailto:/i, '');
    if (plain) onFormatted?.();
    if (linkAnchor && editorEl?.contains(linkAnchor)) {
      linkAnchor.setAttribute('href', href);
      if (linkAnchor.textContent !== text) linkAnchor.textContent = text;
      closeLink();
    } else {
      closeLink();
      document.execCommand('insertHTML', false, `<a href="${escapeHtml(href)}">${escapeHtml(text)}</a>`);
    }
    sync();
  }

  function removeLink() {
    if (linkAnchor && editorEl?.contains(linkAnchor)) linkAnchor.replaceWith(...Array.from(linkAnchor.childNodes));
    closeLink();
    sync();
  }

  function closeLink() {
    linkOpen = false;
    linkError = '';
    linkAnchor = null;
    focusWithSelection();
  }

  function linkKeydown(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === 'Enter') { e.preventDefault(); applyLink(); }
    else if (e.key === 'Escape') { e.preventDefault(); closeLink(); }
  }
</script>

{#snippet icon(path: string, size = 16)}
  <svg width={size} height={size} viewBox="0 0 16 16" aria-hidden="true"><path fill="currentColor" d={path} /></svg>
{/snippet}

{#snippet button(label: string, onclick: (e: MouseEvent) => void, path: string, active = false)}
  <button type="button" class="toolbar-btn" class:active data-tooltip={label} data-tooltip-position="bottom" aria-label={label} aria-pressed={active || undefined} {onclick}>
    {@render icon(path)}
  </button>
{/snippet}

{#snippet quoteButton()}
  {@render button(t('compose.quote'), toggleQuote, 'M3 4.5A1.5 1.5 0 0 1 4.5 3h2A1.5 1.5 0 0 1 8 4.5v2c0 2.1-.9 3.9-2.6 5.3a.5.5 0 0 1-.64-.77C5.86 10.1 6.5 8.95 6.7 8H4.5A1.5 1.5 0 0 1 3 6.5zm6 0A1.5 1.5 0 0 1 10.5 3h2A1.5 1.5 0 0 1 14 4.5v2c0 2.1-.9 3.9-2.6 5.3a.5.5 0 0 1-.64-.77c1.1-.93 1.74-2.08 1.94-3.03h-2.2A1.5 1.5 0 0 1 9 6.5z')}
{/snippet}
{#snippet linkButton()}
  {@render button(t('compose.insertLink'), openLink, 'M4 2a2 2 0 0 0-2 2v4a2 2 0 0 0 2 2h1V9H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1v1a2 2 0 0 0 2-2V4a2 2 0 0 0-2-2zm7 4v1h1a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1H8a1 1 0 0 1-1-1V8a1 1 0 0 1 1-1V6a2 2 0 0 0-2 2v4a2 2 0 0 0 2 2h4a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2z')}
{/snippet}
{#snippet codeButton()}
  {@render button(t('compose.code'), toggleCode, 'M5.85 4.15a.5.5 0 0 1 0 .7L2.71 8l3.14 3.15a.5.5 0 0 1-.7.7l-3.5-3.5a.5.5 0 0 1 0-.7l3.5-3.5a.5.5 0 0 1 .7 0m4.3 0a.5.5 0 0 1 .7 0l3.5 3.5a.5.5 0 0 1 0 .7l-3.5 3.5a.5.5 0 0 1-.7-.7L13.29 8l-3.14-3.15a.5.5 0 0 1 0-.7')}
{/snippet}

<div class="rich-editor" class:compact>
  {#if showToolbar}
    <!-- Toolbar clicks keep the focus and selection in the body. -->
    <!-- svelte-ignore a11y_interactive_supports_focus -->
    <div class="rich-toolbar" class:compact onmousedown={(e) => e.preventDefault()} role="toolbar">
      {@render button(t('compose.bold'), () => exec('bold'), 'M4 3.3C4 2.6 4.6 2 5.3 2h3.3c2 0 3.5 1.7 3.5 3.5c0 .7-.2 1.4-.6 1.9c.7.6 1.2 1.6 1.2 2.8c0 2.4-2 3.7-3.7 3.7H5.3c-.7.1-1.3-.5-1.3-1.2zm2.6 1.3v1.9h2c.5 0 1-.4 1-1c0-.5-.4-1-1-1h-2zm0 4.5v2.4H9c.6 0 1.2-.5 1.2-1.2S9.6 9.1 9 9.1z')}
      {@render button(t('compose.italic'), () => exec('italic'), 'M12.8 2H7a.75.75 0 0 0 0 1.5h2.01l-3.428 9H3.2a.75.75 0 0 0 0 1.5H9a.75.75 0 0 0 0-1.5H7.188l3.428-9H12.8a.75.75 0 0 0 0-1.5')}
      {@render button(t('compose.underline'), () => exec('underline'), 'M4.5 2a.5.5 0 0 1 .5.5V8c0 1.624 1.376 3 3 3s3-1.376 3-3V2.5a.5.5 0 0 1 1 0V8c0 2.176-1.824 4-4 4s-4-1.824-4-4V2.5a.5.5 0 0 1 .5-.5M4 13.5a.5.5 0 0 1 .5-.5h7a.5.5 0 0 1 0 1h-7a.5.5 0 0 1-.5-.5')}
      {#if compact}
        {@render button(t('compose.strikethrough'), () => exec('strikeThrough'), 'M2.5 8a.5.5 0 0 0 0 1h11a.5.5 0 0 0 0-1zM8 2C6 2 4.75 3.12 4.75 4.6c0 .7.25 1.25.68 1.7h1.6c-.6-.38-1.03-.9-1.03-1.7C6 3.75 6.8 3 8 3c1.1 0 1.85.5 2.1 1.3a.5.5 0 0 0 .95-.3C10.65 2.75 9.5 2 8 2m2.7 8H9.5c.6.38 1 .9 1 1.55c0 .85-.9 1.45-2.4 1.45c-1.3 0-2.15-.5-2.45-1.35a.5.5 0 0 0-.95.3C5.15 13.25 6.4 14 8.1 14c2 0 3.4-1 3.4-2.45c0-.6-.27-1.1-.8-1.55')}
      {/if}
      <div class="toolbar-separator"></div>
      {@render button(t('compose.bulletList'), () => exec('insertUnorderedList'), 'M2 4.5a1 1 0 1 0 0-2a1 1 0 0 0 0 2M2 9a1 1 0 1 0 0-2a1 1 0 0 0 0 2m1 3.5a1 1 0 1 1-2 0a1 1 0 0 1 2 0M5.5 3a.5.5 0 0 0 0 1h9a.5.5 0 0 0 0-1zM5 8a.5.5 0 0 1 .5-.5h9a.5.5 0 0 1 0 1h-9A.5.5 0 0 1 5 8m.5 4a.5.5 0 0 0 0 1h9a.5.5 0 0 0 0-1z')}
      {@render button(t('compose.numberList'), () => exec('insertOrderedList'), 'M2.5 1.5a.5.5 0 0 1 .5.5v3h.5a.5.5 0 0 1 0 1h-2a.5.5 0 0 1 0-1H2V3h-.5a.5.5 0 0 1 0-1zM1.6 8.2c.3-.5.9-.7 1.4-.7c.7 0 1.5.4 1.5 1.3c0 .6-.4 1-.8 1.3l-.6.4h.9a.5.5 0 0 1 0 1h-2a.5.5 0 0 1-.4-.8l1.5-1.2c.3-.3.4-.4.4-.6c0-.2-.2-.3-.5-.3c-.2 0-.4.1-.5.2a.5.5 0 0 1-.9-.6M7.5 3a.5.5 0 0 0 0 1h6a.5.5 0 0 0 0-1zm0 4a.5.5 0 0 0 0 1h6a.5.5 0 0 0 0-1zm0 4a.5.5 0 0 0 0 1h6a.5.5 0 0 0 0-1z')}
      <div class="toolbar-separator"></div>
      {#if compact}
        {@render button(t('compose.highlight'), () => exec('hiliteColor', '#fff3a3', true), 'M10.6 1.8a1.5 1.5 0 0 1 2.1 0l1.5 1.5a1.5 1.5 0 0 1 0 2.1L8.4 11.2l-3.6-3.6zM4.1 8.3l3.6 3.6l-.9.9H4.5l-.5.5H1.5l2.1-2.1v-2zM1 14h14v1H1z')}
        {@render button(t('compose.textColour'), (e) => openMenu('colour', e), 'M8.5 2.3a.5.5 0 0 0-.93 0L4.04 11.3a.5.5 0 0 0 .93.38L6 9h4l1.03 2.68a.5.5 0 0 0 .93-.36zM6.38 8L8 3.9L9.62 8zM2 13h12v2H2z', menu === 'colour')}
        {@render button(t('compose.textSize'), (e) => openMenu('size', e), 'M5.5 3a.5.5 0 0 1 .47.33l3.5 9.5a.5.5 0 0 1-.94.34L7.4 10H3.6l-1.13 3.17a.5.5 0 0 1-.94-.34l3.5-9.5A.5.5 0 0 1 5.5 3M3.97 9h3.06L5.5 4.84zm8.03-3a.5.5 0 0 1 .46.3l2.5 6a.5.5 0 0 1-.92.4L13.4 11h-2.8l-.64 1.7a.5.5 0 0 1-.92-.4l2.5-6A.5.5 0 0 1 12 6m-1 4h2l-1-2.6z', menu === 'size')}
        <div class="toolbar-separator"></div>
        {@render quoteButton()}
        {@render linkButton()}
        {@render codeButton()}
        <div class="toolbar-separator"></div>
        {@render button(t('compose.insertEmoji'), (e) => openEmoji(e.currentTarget as HTMLElement), 'M6.25 7.75a.75.75 0 1 0 0-1.5a.75.75 0 0 0 0 1.5m-.114 1.917a.5.5 0 1 0-.745.667A3.5 3.5 0 0 0 8 11.5a3.5 3.5 0 0 0 2.609-1.166a.5.5 0 0 0-.745-.667A2.5 2.5 0 0 1 8 10.5c-.74 0-1.405-.321-1.864-.833M10.5 7A.75.75 0 1 1 9 7a.75.75 0 0 1 1.5 0M14 8A6 6 0 1 0 2 8a6 6 0 0 0 12 0M3 8a5 5 0 1 1 10 0A5 5 0 0 1 3 8')}
        <span class="toolbar-spacer"></span>
        {@render toolbarEnd?.()}
      {:else}
        {@render quoteButton()}
        {@render codeButton()}
        {@render linkButton()}
        {@render toolbarExtra?.()}
        {@render button(t('compose.insertEmoji'), (e) => openEmoji(e.currentTarget as HTMLElement), 'M6.25 7.75a.75.75 0 1 0 0-1.5a.75.75 0 0 0 0 1.5m-.114 1.917a.5.5 0 1 0-.745.667A3.5 3.5 0 0 0 8 11.5a3.5 3.5 0 0 0 2.609-1.166a.5.5 0 0 0-.745-.667A2.5 2.5 0 0 1 8 10.5c-.74 0-1.405-.321-1.864-.833M10.5 7A.75.75 0 1 1 9 7a.75.75 0 0 1 1.5 0M14 8A6 6 0 1 0 2 8a6 6 0 0 0 12 0M3 8a5 5 0 1 1 10 0A5 5 0 0 1 3 8')}
      {/if}

      {#if menu}
        <div class="menu-overlay" onmousedown={() => (menu = null)} role="presentation"></div>
        <div class="rich-menu" style={menuStyle} role="menu">
          {#if menu === 'colour'}
            <div class="colour-row">
              {#each COLOURS as colour (colour)}
                <button type="button" role="menuitem" class="colour-swatch" style:background={colour} aria-label={colour} onclick={() => { menu = null; exec('foreColor', colour, true); }}></button>
              {/each}
            </div>
          {:else}
            {#each SIZES as [key, size] (size)}
              <button type="button" role="menuitem" class="rich-menu-item" onclick={() => { menu = null; exec('fontSize', size, true); }}>{t(key)}</button>
            {/each}
          {/if}
        </div>
      {/if}
    </div>
  {/if}

  {@render between?.()}

  <div class="rich-body-wrap" bind:this={wrapEl}>
    <div
      class="rich-body"
      contenteditable="true"
      role="textbox"
      tabindex="0"
      aria-multiline="true"
      aria-label={ariaLabel || t('compose.messageBody')}
      bind:this={editorEl}
      oninput={sync}
      onpaste={handlePaste}
      onkeydown={handleKeydown}
      onblur={() => leavePre(null)}
      onscroll={refreshBlocks}
      data-placeholder={placeholder || t('compose.messagePlaceholder')}
    ></div>
    {#each blocks as b (b.el)}
      {@const formattable = canFormat(b.lang)}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="code-tools" style="top:{b.top + 5}px; right:{b.right + 6}px"
        onmousedown={(e) => { if (!(e.target instanceof HTMLSelectElement)) e.preventDefault(); }}>
        {#if blockMessage?.el === b.el}<span class="code-message" role="status">{blockMessage.text}</span>{/if}
        <select class="code-lang" aria-label={t('compose.codeLanguage')} value={b.lang} onchange={(e) => setLanguage(b.el, (e.currentTarget as HTMLSelectElement).value)}>
          <option value={PLAIN}>{t('compose.plainText')}</option>
          {#each LANGUAGES as l (l.id)}<option value={l.id}>{l.label}</option>{/each}
        </select>
        <button type="button" class="code-format" aria-disabled={!formattable}
          title={formattable ? t('compose.formatCode') : t('compose.formatUnavailable')}
          onclick={() => { if (formattable) void formatBlockCode(b.el); }}>{t('compose.formatButton')}</button>
      </div>
    {/each}
  </div>
</div>

{#if showEmojiPicker}
  <div class="emoji-overlay" onclick={() => (showEmojiPicker = false)} role="presentation"></div>
  <div class="emoji-picker" style={emojiPickerStyle}>
    <div class="emoji-picker-header">
      <span class="emoji-picker-title">{t('compose.emoji')}</span>
      <button type="button" class="emoji-picker-close" onclick={() => (showEmojiPicker = false)} aria-label={t('compose.closeEmojiPicker')}>
        <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/></svg>
      </button>
    </div>
    <div class="emoji-picker-body">
      {#each EMOJI_GROUPS as group (group.key)}
        <div class="emoji-group">
          <div class="emoji-group-label">{t(group.key)}</div>
          <div class="emoji-grid">
            {#each group.emojis as emoji (emoji)}
              <button type="button" class="emoji-btn" onclick={() => insertEmoji(emoji)} aria-label={emoji}>{emoji}</button>
            {/each}
          </div>
        </div>
      {/each}
    </div>
  </div>
{/if}

{#if linkOpen}
  <div class="menu-overlay" onmousedown={closeLink} role="presentation"></div>
  <div class="link-popover" style={linkStyle} role="dialog" aria-label={t('compose.insertLink')}>
    <label class="link-field">
      <span>{t('compose.linkText')}</span>
      <input autocomplete="off" type="text" bind:value={linkText} bind:this={linkTextEl} onkeydown={linkKeydown} />
    </label>
    <label class="link-field">
      <span>{t('compose.linkAddress')}</span>
      <input autocomplete="off" type="url" placeholder="https://" bind:value={linkHref} bind:this={linkHrefEl} onkeydown={linkKeydown} oninput={() => (linkError = '')} />
    </label>
    {#if linkError}<span class="link-error" role="alert">{linkError}</span>{/if}
    <div class="link-actions">
      {#if linkAnchor}<button type="button" class="link-btn" onclick={removeLink}>{t('compose.removeLink')}</button>{/if}
      <span class="toolbar-spacer"></span>
      <button type="button" class="link-btn" onclick={closeLink}>{t('common.cancel')}</button>
      <button type="button" class="link-btn primary" onclick={applyLink}>{linkAnchor ? t('common.save') : t('compose.insert')}</button>
    </div>
  </div>
{/if}

<style>
  .rich-editor {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .rich-editor.compact {
    flex: none;
    gap: 6px;
    overflow: visible;
  }

  /* ── Toolbar ── */
  .rich-toolbar {
    display: flex;
    align-items: center;
    gap: 1px;
    padding: 6px 0;
    margin: 0 24px;
    border-bottom: 1px solid var(--border-light);
    flex-shrink: 0;
  }

  .rich-toolbar.compact {
    flex-wrap: wrap;
    margin: 0;
    padding: 0 0 4px;
  }

  .toolbar-btn {
    width: 28px;
    height: 28px;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: 4px;
    color: var(--text-secondary);
    transition: background 0.1s;
  }

  .rich-toolbar.compact .toolbar-btn {
    width: 26px;
    height: 26px;
  }

  .toolbar-btn:hover,
  .toolbar-btn.active {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .toolbar-separator {
    width: 1px;
    height: 18px;
    background: var(--border-light);
    margin: 0 4px;
    flex-shrink: 0;
  }

  .toolbar-spacer {
    flex: 1;
  }

  .menu-overlay {
    position: fixed;
    inset: 0;
    z-index: 9999;
  }

  .rich-menu {
    z-index: 10000;
    min-width: 120px;
    padding: 4px;
    background: var(--bg-primary);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 4px 12px rgba(0, 0, 0, 0.15);
  }

  .rich-menu-item {
    display: block;
    width: 100%;
    padding: 5px 10px;
    text-align: left;
    font-size: 13px;
    border-radius: 4px;
    color: var(--text-primary);
  }

  .rich-menu-item:hover {
    background: var(--bg-hover);
  }

  .colour-row {
    display: flex;
    gap: 4px;
  }

  .colour-swatch {
    width: 20px;
    height: 20px;
    border-radius: 50%;
    border: 1px solid var(--border);
  }

  /* ── Body ── */
  .rich-body-wrap {
    position: relative;
    flex: 1;
    overflow: hidden;
    padding: 0 24px;
  }

  /* A code block's header row: language dropdown and Format button, inside the block's top edge.
     The room for it is editor-only padding; the sent block keeps its inline padding. */
  .rich-body :global(pre) {
    padding-top: 38px !important;
  }

  .code-tools {
    position: absolute;
    z-index: 2;
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
  }

  .code-lang,
  .code-format {
    height: 26px;
    padding: 0 8px;
    font-size: 13px;
    color: var(--text-primary);
    background: var(--bg-primary);
    border: 1px solid var(--border);
    border-radius: 4px;
  }

  .code-lang {
    cursor: pointer;
  }

  .code-lang:focus-visible,
  .code-format:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }

  .code-format:hover:not([aria-disabled="true"]) {
    background: var(--bg-hover);
  }

  .code-format[aria-disabled="true"] {
    color: var(--text-secondary);
    opacity: 0.6;
    cursor: default;
  }

  .code-message {
    padding: 0 4px;
    color: var(--danger, #d13438);
    white-space: nowrap;
  }

  .rich-editor.compact .rich-body-wrap {
    flex: none;
    overflow: visible;
    padding: 0;
  }

  .rich-body {
    position: relative;
    width: 100%;
    height: 100%;
    border: none;
    outline: none;
    font-family: inherit;
    font-size: 14px;
    line-height: 1.6;
    color: var(--text-primary);
    padding: 12px 0;
    background: transparent;
    overflow-y: auto;
    word-wrap: break-word;
  }

  /* The reply box: four lines to start, growing to half the pane (--editor-max), then scrolling. */
  .rich-editor.compact .rich-body {
    height: auto;
    min-height: 5.6em;
    max-height: var(--editor-max, 300px);
    padding: 2px 0;
    font-size: 13px;
    line-height: 1.4;
  }

  .rich-body:empty::before {
    content: attr(data-placeholder);
    color: var(--text-tertiary);
    pointer-events: none;
  }

  .rich-body :global(.quote-block ul),
  .rich-body :global(.quote-block ol) {
    padding-left: 20px;
    margin: 4px 0;
  }

  .rich-body :global(.quote-block li) {
    margin: 0;
    padding: 0;
  }

  /* Quoted mail, signatures, quotes and code are authored against a white canvas
     (inline colours travel with the sent HTML). The editor renders them directly in a
     theme-coloured element, so in dark theme those colours land dark-on-dark.
     Override at display time only: the sent document's colours stay untouched. */
  :global([data-theme="dark"]) .rich-body :global(.quote-block),
  :global([data-theme="dark"]) .rich-body :global(.quote-block *:not(a)),
  :global([data-theme="dark"]) .rich-body :global(.signature-block),
  :global([data-theme="dark"]) .rich-body :global(.signature-block *:not(a)),
  :global([data-theme="dark"]) .rich-body :global(blockquote) {
    color: var(--text-secondary) !important;
  }

  :global([data-theme="dark"]) .rich-body :global(pre),
  :global([data-theme="dark"]) .rich-body :global(code) {
    background: var(--bg-secondary) !important;
    border-color: var(--border) !important;
    color: var(--text-primary) !important;
  }

  /* Syntax colours are chosen for a white page; in dark theme they are shown turned round. */
  :global([data-theme="dark"]) .rich-body :global(pre span[style]) {
    filter: invert(1) hue-rotate(180deg);
  }

  /* The caret belongs to the editor, not the document. Mail written in WebKit
     clients (Apple Mail, Safari) inlines `caret-color: rgb(0, 0, 0)` on its
     elements, so editing inside such quoted content draws a black caret —
     invisible on the dark theme's canvas. Display-time only, like the rule
     above: the inline styles in the sent document stay untouched. */
  .rich-body,
  .rich-body :global(*) {
    caret-color: var(--text-primary) !important;
  }

  /* Restore list styles inside editor (global reset strips them) */
  .rich-body :global(ul),
  .rich-body :global(ol) {
    padding-left: 24px;
    margin: 4px 0;
  }

  .rich-body :global(ul) {
    list-style-type: disc;
  }

  .rich-body :global(ol) {
    list-style-type: decimal;
  }

  .rich-body :global(li) {
    margin: 2px 0;
  }

  .rich-body :global(hr) {
    margin-block-start: 0.5em;
    margin-block-end: 0.5em;
  }

  /* ── Link popover ── */
  .link-popover {
    z-index: 10000;
    width: 300px;
    padding: 10px 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    background: var(--bg-primary);
    border: 1px solid var(--border);
    border-radius: 8px;
    box-shadow: var(--shadow-lg, 0 8px 24px rgba(0, 0, 0, 0.14));
  }

  .link-field {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .link-field input {
    padding: 5px 8px;
    font-size: 13px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--bg-primary);
    color: var(--text-primary);
    outline: none;
  }

  .link-field input:focus {
    border-color: var(--accent-text);
  }

  .link-error {
    font-size: 12px;
    color: var(--danger, #d13438);
  }

  .link-actions {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .link-btn {
    padding: 4px 12px;
    font-size: 12px;
    border-radius: 4px;
    color: var(--text-secondary);
    border: 1px solid var(--border);
  }

  .link-btn:hover {
    background: var(--bg-hover);
  }

  .link-btn.primary {
    background: var(--accent);
    color: var(--text-on-accent);
    border-color: var(--accent-text);
    font-weight: 600;
  }

  /* ── Emoji Picker ── */
  .emoji-overlay {
    position: fixed;
    inset: 0;
    z-index: 9999;
  }

  .emoji-picker {
    position: fixed;
    width: 320px;
    max-height: 340px;
    background: var(--bg-primary);
    border: 1px solid var(--border);
    border-radius: 8px;
    box-shadow: 0 8px 24px rgba(0,0,0,0.14);
    z-index: 10000;
    display: flex;
    flex-direction: column;
  }

  .emoji-picker-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 10px 12px 6px;
    flex-shrink: 0;
  }

  .emoji-picker-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .emoji-picker-close {
    width: 24px;
    height: 24px;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: 4px;
    color: var(--text-secondary);
    background: none;
    border: none;
    cursor: pointer;
  }

  .emoji-picker-close:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .emoji-picker-body {
    overflow-y: auto;
    padding: 0 12px 10px;
    flex: 1;
  }

  .emoji-group {
    margin-bottom: 8px;
  }

  .emoji-group-label {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
    text-transform: uppercase;
    letter-spacing: 0.5px;
    padding: 6px 0 4px;
    position: sticky;
    top: 0;
    background: var(--bg-primary);
  }

  .emoji-grid {
    display: grid;
    grid-template-columns: repeat(8, 1fr);
    gap: 2px;
  }

  .emoji-btn {
    width: 34px;
    height: 34px;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 18px;
    border: none;
    background: none;
    border-radius: 6px;
    cursor: pointer;
    transition: background 0.1s;
  }

  .emoji-btn:hover {
    background: var(--bg-hover);
  }
</style>
