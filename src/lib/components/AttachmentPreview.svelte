<script lang="ts">
  /**
   * AttachmentPreview.svelte — an attachment shown inside the app.
   *
   * Bytes come from the backend as a buffer and are shown from a blob URL: PDF in the webview's own viewer,
   * images as images (SVG through <img>, which runs no script), text as text, audio and video in the player.
   * Nothing here loads remote content. Other types show their name, type and size with Open and Save As.
   */
  import type { Attachment } from '$lib/types';
  import { t } from '$lib/i18n/index.svelte';
  import { getExtension, shouldForceSaveAs } from '$lib/utils/attachments';
  import { blockedTypes } from '$lib/blockedTypes.svelte';

  interface Props {
    attachments: Attachment[];
    /** Position in `attachments` shown first. */
    start: number;
    load: (index: number) => Promise<ArrayBuffer>;
    onOpen: (index: number) => void;
    onSave: (index: number, filename: string) => void;
    /** Put the attachment on the clipboard as a file. */
    onCopy?: (index: number) => void;
    onClose: () => void;
  }

  let { attachments, start, load, onOpen, onSave, onCopy, onClose }: Props = $props();

  const TEXT_LIMIT = 1024 * 1024;
  const KINDS: Record<string, { kind: 'pdf' | 'image' | 'text' | 'audio' | 'video'; mime: string }> = {
    pdf: { kind: 'pdf', mime: 'application/pdf' },
    png: { kind: 'image', mime: 'image/png' }, jpg: { kind: 'image', mime: 'image/jpeg' }, jpeg: { kind: 'image', mime: 'image/jpeg' },
    gif: { kind: 'image', mime: 'image/gif' }, webp: { kind: 'image', mime: 'image/webp' }, bmp: { kind: 'image', mime: 'image/bmp' },
    svg: { kind: 'image', mime: 'image/svg+xml' },
    txt: { kind: 'text', mime: 'text/plain' }, csv: { kind: 'text', mime: 'text/plain' }, json: { kind: 'text', mime: 'text/plain' },
    xml: { kind: 'text', mime: 'text/plain' }, md: { kind: 'text', mime: 'text/plain' }, log: { kind: 'text', mime: 'text/plain' },
    mp3: { kind: 'audio', mime: 'audio/mpeg' }, wav: { kind: 'audio', mime: 'audio/wav' }, ogg: { kind: 'audio', mime: 'audio/ogg' },
    m4a: { kind: 'audio', mime: 'audio/mp4' }, aac: { kind: 'audio', mime: 'audio/aac' }, flac: { kind: 'audio', mime: 'audio/flac' },
    opus: { kind: 'audio', mime: 'audio/ogg' },
    mp4: { kind: 'video', mime: 'video/mp4' }, m4v: { kind: 'video', mime: 'video/mp4' }, webm: { kind: 'video', mime: 'video/webm' },
    ogv: { kind: 'video', mime: 'video/ogg' }, mov: { kind: 'video', mime: 'video/mp4' },
  };

  let position = $state(0);
  $effect(() => { position = Math.max(0, Math.min(attachments.length - 1, start)); });
  let current = $derived(attachments[position]);
  let blocked = $derived(current ? shouldForceSaveAs(current.filename, current.mimeType, blockedTypes.list) : true);
  let shape = $derived(current && !blocked ? KINDS[getExtension(current.filename)] : undefined);

  let url = $state<string | null>(null);
  let text = $state<string | null>(null);
  let failed = $state('');
  let loading = $state(false);

  $effect(() => {
    const att = current;
    const s = shape;
    url = null; text = null; failed = '';
    if (!att || !s) return;
    let cancelled = false;
    let made: string | null = null;
    loading = true;
    load(att.index)
      .then((buf) => {
        if (cancelled) return;
        if (s.kind === 'text') {
          text = new TextDecoder().decode(buf.slice(0, TEXT_LIMIT));
        } else {
          made = URL.createObjectURL(new Blob([buf], { type: s.mime }));
          url = made;
        }
      })
      .catch((e) => { if (!cancelled) failed = String(e); })
      .finally(() => { if (!cancelled) loading = false; });
    return () => {
      cancelled = true;
      if (made) URL.revokeObjectURL(made);
    };
  });

  function size(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  function step(by: number) {
    const next = position + by;
    if (next >= 0 && next < attachments.length) position = next;
  }

  function keydown(ev: KeyboardEvent) {
    ev.stopPropagation();
    if (ev.key === 'Escape') { ev.preventDefault(); onClose(); }
    else if (ev.key === 'ArrowLeft') { ev.preventDefault(); step(-1); }
    else if (ev.key === 'ArrowRight') { ev.preventDefault(); step(1); }
    else if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === 's') { ev.preventDefault(); if (current) onSave(current.index, current.filename); }
  }

  function focusSelf(node: HTMLElement) {
    node.focus();
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="attach-preview" role="dialog" aria-modal="true" aria-label={current?.filename ?? ''} tabindex="-1" use:focusSelf onkeydown={keydown}>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="attach-preview-backdrop" onclick={onClose}></div>
  {#if current}
    <div class="attach-preview-card">
      <header class="attach-preview-head">
        <button class="attach-preview-btn" disabled={position === 0} aria-label={t('readingPane.attachPrevious')} title={t('readingPane.attachPrevious')} onclick={() => step(-1)}>‹</button>
        <span class="attach-preview-title">{current.filename}{#if current.size > 0}<span class="attach-preview-size"> · {size(current.size)}</span>{/if}</span>
        <button class="attach-preview-btn" disabled={position === attachments.length - 1} aria-label={t('readingPane.attachNext')} title={t('readingPane.attachNext')} onclick={() => step(1)}>›</button>
        <span class="attach-preview-spacer"></span>
        <button class="attach-preview-action" disabled={blocked} onclick={() => onOpen(current.index)}>
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M14 3h7v7M21 3l-9 9" /><path d="M19 14v6a1 1 0 01-1 1H4a1 1 0 01-1-1V6a1 1 0 011-1h6" /></svg>
          {t('readingPane.attachOpen')}
        </button>
        {#if onCopy}
          <button class="attach-preview-action" disabled={blocked} onclick={() => onCopy(current.index)}>
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="8" y="8" width="13" height="13" rx="2" /><path d="M16 8V4a1 1 0 00-1-1H4a1 1 0 00-1 1v11a1 1 0 001 1h4" /></svg>
            {t('readingPane.attachCopy')}
          </button>
        {/if}
        <button class="attach-preview-action" onclick={() => onSave(current.index, current.filename)}>
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 3v12M7 10l5 5 5-5" /><path d="M4 17v3a1 1 0 001 1h14a1 1 0 001-1v-3" /></svg>
          {t('readingPane.attachSaveAs')}
        </button>
        <button class="attach-preview-btn" aria-label={t('common.close')} title={t('common.close')} onclick={onClose}>✕</button>
      </header>
      <div class="attach-preview-body">
        {#if failed}
          <p class="attach-preview-info">{failed}</p>
        {:else if shape && loading}
          <p class="attach-preview-info">{t('common.loading')}</p>
        {:else if shape?.kind === 'pdf' && url}
          <iframe class="attach-preview-frame" src={url} title={current.filename}></iframe>
        {:else if shape?.kind === 'image' && url}
          <img class="attach-preview-image" src={url} alt={current.filename} />
        {:else if shape?.kind === 'audio' && url}
          <audio controls src={url}></audio>
        {:else if shape?.kind === 'video' && url}
          <!-- svelte-ignore a11y_media_has_caption -->
          <video class="attach-preview-video" controls src={url}></video>
        {:else if shape?.kind === 'text' && text !== null}
          <pre class="attach-preview-text">{text}</pre>
        {:else}
          <div class="attach-preview-info">
            <p class="attach-preview-name">{current.filename}</p>
            <p>{current.mimeType || getExtension(current.filename)}{#if current.size > 0} · {size(current.size)}{/if}</p>
          </div>
        {/if}
      </div>
    </div>
  {/if}
</div>

<style>
  .attach-preview {
    position: fixed;
    inset: 0;
    z-index: 2000;
    display: flex;
    align-items: center;
    justify-content: center;
    outline: none;
  }
  .attach-preview-backdrop {
    position: absolute;
    inset: 0;
    background: rgba(0, 0, 0, 0.55);
  }
  .attach-preview-card {
    position: relative;
    width: min(1100px, 92vw);
    height: 88vh;
    display: flex;
    flex-direction: column;
    background: var(--bg-primary);
    border: 1px solid var(--border-primary);
    border-radius: 8px;
    overflow: hidden;
  }
  .attach-preview-head {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 10px;
    border-bottom: 1px solid var(--border-light);
  }
  .attach-preview-title {
    font-weight: 600;
    font-size: 13px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .attach-preview-size {
    font-weight: 400;
    color: var(--text-secondary);
  }
  .attach-preview-spacer {
    flex: 1;
  }
  .attach-preview-btn,
  .attach-preview-action {
    padding: 4px 8px;
    border-radius: 4px;
    font-size: 13px;
    color: var(--text-primary);
  }
  .attach-preview-action {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .attach-preview-btn:hover:not(:disabled),
  .attach-preview-action:hover:not(:disabled) {
    background: var(--bg-hover);
  }
  .attach-preview-btn:disabled,
  .attach-preview-action:disabled {
    opacity: 0.35;
  }
  .attach-preview-body {
    flex: 1;
    min-height: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: auto;
    background: var(--bg-secondary);
  }
  .attach-preview-frame {
    width: 100%;
    height: 100%;
    border: none;
  }
  .attach-preview-image,
  .attach-preview-video {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
  }
  .attach-preview-text {
    align-self: stretch;
    width: 100%;
    margin: 0;
    padding: 12px;
    font-size: 12px;
    white-space: pre-wrap;
    word-break: break-word;
    color: var(--text-primary);
  }
  .attach-preview-info {
    text-align: center;
    color: var(--text-secondary);
    font-size: 13px;
  }
  .attach-preview-name {
    font-weight: 600;
    color: var(--text-primary);
  }
</style>
