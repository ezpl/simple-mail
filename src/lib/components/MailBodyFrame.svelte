<script lang="ts">
  // One message body in a sandboxed iframe, sized to its content. The reading
  // pane holds one of these per message shown.
  import { beginRenderTrace, DISABLED_TRACE, type RenderTrace } from '$lib/renderTrace';
  import { open } from '@tauri-apps/plugin-shell';
  import { t } from '$lib/i18n/index.svelte';
  import { untrack } from 'svelte';
  import { zoom, handleZoomWheel } from '$lib/zoom.svelte';

  interface Props {
    /** The complete document, as built by buildMailDocument. */
    html: string;
    darkMode?: boolean;
    onFocus?: () => void;
    onHoverLink?: (href: string | null) => void;
  }

  let { html, darkMode = false, onFocus, onHoverLink }: Props = $props();

  let iframeEl: HTMLIFrameElement | undefined = $state();

  /** Resize the iframe to match its content.  Only grows (never shrinks)
   *  after the initial sizing to avoid scroll-jump while reading.
   *
   *  Measures the document's own geometry rather than an injected sentinel
   *  element, for two reasons learned the hard way:
   *
   *  1. `doc.close()` can return while the parser is still streaming the
   *     document (a render-blocking `@import` does this), so an element
   *     appended "at the end of body" freezes mid-document and everything
   *     the parser adds after it goes unmeasured — the mail shows only its
   *     top part, forever.
   *  2. The email's own CSS applies to anything we inject: a stock Gmail
   *     dark-mode hack (`img+div{display:none}`) hid the sentinel outright.
   *
   *  Trusting document geometry instead requires our `height:auto` reset to
   *  win the cascade against email boilerplate like `body{height:100%
   *  !important}` — bodySrcdoc guarantees that by repeating the geometry
   *  rules after the content, winning equal-specificity ties on source
   *  order. */
  let iframeInitialized = false;
  /** Timing for the document currently being rendered. No-op unless tracing is
   *  switched on — see $lib/renderTrace. */
  let renderTrace: RenderTrace = DISABLED_TRACE;

  /** Returns the height it measured, or null if the document wasn't ready. */
  function resizeIframe(iframe: HTMLIFrameElement): number | null {
    try {
      const doc = iframe.contentDocument;
      if (!doc?.body) return null;
      renderTrace.measure();

      // Fixed-width mail wider than the pane would be clipped on the right
      // (scrolling="no"). Engage squeeze mode (see geometryCss) to relax the
      // fixed widths. Engage-only: removing it when the overflow disappears
      // would re-create the overflow and oscillate; a fresh document (next
      // message, or re-selecting this one) starts un-squeezed anyway.
      const de = doc.documentElement;
      if (de.scrollWidth > de.clientWidth + 1 && !de.classList.contains('__mailSqueeze')) {
        de.classList.add('__mailSqueeze');
      }

      // Zoomed text: the body's own scroll height is in unzoomed pixels, its box on screen is not.
      const zoomed = !!doc.body.style.zoom;
      const h = Math.ceil(Math.max(
        doc.documentElement.getBoundingClientRect().height,
        zoomed ? doc.body.getBoundingClientRect().bottom : doc.body.scrollHeight,
      ));
      const cur = parseInt(iframe.style.height) || 0;

      // First sizing: allow shrink. After that only grow.
      // `> 1`, not `> 0`: a render-blocked document (stylesheet import still
      // loading) reports ~1px — initializing on that locks the pane collapsed.
      if (!iframeInitialized) {
        if (h > 1) {
          iframe.style.height = h + 'px';
          iframeInitialized = true;
          renderTrace.mark('firstSize');
          renderTrace.resized(h);
        }
      } else if (h > cur) {
        iframe.style.height = h + 'px';
        renderTrace.resized(h);
      }
      return h;
    } catch { /* cross-origin – ignore */ }
    return null;
  }

  /** Coalesce every resize trigger onto one measurement per animation frame.
   *
   *  A mail with 79 images fires ~90 triggers while it loads — one per image,
   *  plus the ResizeObserver, the MutationObserver and the poll. Called
   *  directly, each one reads layout (`scrollWidth`, `getBoundingClientRect`,
   *  `scrollHeight`) and then writes `iframe.style.height`, so every trigger
   *  forces a synchronous layout and dirties the one after it.
   *
   *  Batching collapses that to one measurement per frame. Dark theme benefits
   *  a little more — `darkCss` filters the iframe root, so each repaint also
   *  re-runs the invert (measured at +1.2ms per resize on a 79-image digest in
   *  Chromium) — but the win is mostly the layout thrash, which both themes pay
   *  equally. This is not a fix for the dark-theme render delay; that cause is
   *  still unidentified, and the filter is too cheap to account for it. */
  function makeResizeScheduler(iframe: HTMLIFrameElement) {
    let frame = 0;
    // Retry budget for the initial sizing. A render-blocked document measures
    // ~1px and can't initialize (see resizeIframe), so keep asking until it
    // resolves — bounded, since a genuinely empty mail never exceeds 1px.
    let initialRetries = 60;
    const run = () => {
      frame = 0;
      resizeIframe(iframe);
      if (!iframeInitialized && initialRetries-- > 0) schedule();
    };
    const schedule = () => { if (!frame) frame = requestAnimationFrame(run); };
    const cancel = () => { if (frame) cancelAnimationFrame(frame); frame = 0; };
    return { schedule, cancel };
  }

  /** Drops the observers, timers and pending frame belonging to the document
   *  currently in the iframe. Every message switch replaces that document, and
   *  without this the previous message's poll and observers keep firing against
   *  the new one. */
  let teardownIframe: (() => void) | null = null;

  /** Replace an animated image with its first frame.
   *
   *  WebKit decodes an animated GIF frame by frame as it plays and keeps the
   *  frames: a marketing mail with three animated headers measured +475 MB in
   *  the web process, held until memory pressure that a large machine never
   *  reaches. Nothing in mail needs to move, so the image is drawn once to a
   *  canvas — the frame showing at load, which is the first — and the canvas
   *  takes its place. The GIF then has no client and no further frame is
   *  decoded.
   *
   *  The canvas replaces the element rather than feeding a re-encoded still
   *  back into `src`, because a remote image taints the canvas and its pixels
   *  cannot be read back; it can still be displayed. Sizing attributes and
   *  inline style carry over, and the document CSS sizes `canvas` like `img`.
   *  Mail CSS that selects `img` by tag will not reach the canvas — an
   *  accepted difference for an image that was going to animate.
   *
   *  Only images whose URL names a frame-based animated format — GIF, WebP,
   *  APNG — are frozen: the bytes cannot be sniffed cross-origin, and freezing
   *  every image would break the mail CSS that selects `img` for no memory
   *  gain, since a still image decodes to one frame either way. A WebP or PNG
   *  may of course be still; freezing one costs nothing. An animated PNG
   *  served as plain `.png` slips through, as does any animation served
   *  without an extension. SVG is left alone: its animations re-rasterize a
   *  single bitmap rather than caching frames, so they cost CPU, not memory. */
  function freezeAnimatedImage(img: HTMLImageElement) {
    const doc = img.ownerDocument;
    if (!img.isConnected || img.naturalWidth === 0 || img.naturalHeight === 0) return;
    const canvas = doc.createElement('canvas');

    // Presentation first, bitmap last: assigning a canvas's `width` or
    // `height` — attribute or property — discards its drawing, so nothing
    // below may touch them after drawImage. The image's own `width`/`height`
    // attributes are therefore not copied as attributes; where the inline
    // style does not already size the element they become CSS instead, which
    // is how they sized the image, with `height:auto` in the document CSS
    // keeping the bitmap's aspect either way.
    for (const name of ['style', 'class', 'id', 'title', 'align']) {
      const value = img.getAttribute(name);
      if (value !== null) canvas.setAttribute(name, value);
    }
    const widthAttr = img.getAttribute('width');
    const heightAttr = img.getAttribute('height');
    if (widthAttr && !canvas.style.width && /^\d+$/.test(widthAttr)) canvas.style.width = `${widthAttr}px`;
    if (heightAttr && !canvas.style.height && /^\d+$/.test(heightAttr)) canvas.style.height = `${heightAttr}px`;
    // What the mail's stylesheet did to the image by tag — `td img{display:
    // block}` is boilerplate — will not reach a canvas, so the resolved values
    // of the layout-affecting properties are pinned inline.
    const computed = doc.defaultView?.getComputedStyle(img);
    if (computed) {
      for (const prop of ['display', 'float', 'vertical-align', 'margin-top', 'margin-right',
                          'margin-bottom', 'margin-left', 'border-radius', 'object-fit'] as const) {
        if (!canvas.style.getPropertyValue(prop)) canvas.style.setProperty(prop, computed.getPropertyValue(prop));
      }
    }
    const alt = img.getAttribute('alt');
    if (alt) canvas.setAttribute('aria-label', alt);
    canvas.setAttribute('role', 'img');
    canvas.dataset.frozenFrom = img.currentSrc || img.src;

    canvas.width = img.naturalWidth;
    canvas.height = img.naturalHeight;
    try {
      const ctx = canvas.getContext('2d');
      if (!ctx) return;
      ctx.drawImage(img, 0, 0);
    } catch {
      return; // leave the image as it is rather than blank it
    }
    img.replaceWith(canvas);
  }

  function isAnimatedImageCandidate(img: HTMLImageElement): boolean {
    try {
      return /\.(gif|webp|apng)$/i.test(new URL(img.currentSrc || img.src, 'https://mail.invalid/').pathname);
    } catch {
      return false;
    }
  }

  /** Freeze every candidate in `doc` that has loaded, and arrange for the
   *  rest to be frozen as they load. Safe to run more than once. */
  function freezeAnimatedImages(doc: Document) {
    doc.querySelectorAll('img').forEach((img) => {
      if (img.dataset.freezeArmed === '1' || !isAnimatedImageCandidate(img)) return;
      img.dataset.freezeArmed = '1';
      if (img.complete) {
        freezeAnimatedImage(img);
      } else {
        img.addEventListener('load', () => freezeAnimatedImage(img), { once: true });
      }
    });
  }

  /** Write HTML into the iframe via document.write() instead of srcdoc.
   *  This forces synchronous parsing and avoids Chromium srcdoc rendering
   *  bugs where content isn't fully painted on first load. */
  function writeIframeContent(iframe: HTMLIFrameElement, html: string) {
    try {
      const doc = iframe.contentDocument;
      if (!doc) return;
      teardownIframe?.();
      // `filtered` is read off the generated document rather than the theme:
      // mail that styles itself for dark backgrounds renders unfiltered in both.
      // Held locally as well as in `renderTrace`: the closures below must
      // publish *this* render's timings even if a newer message has already
      // replaced the current trace by the time they run.
      const trace = beginRenderTrace({
        darkMode,
        filtered: html.includes('filter:invert'),
        docBytes: html.length,
        images: (html.match(/<img/gi) || []).length,
      });
      renderTrace = trace;
      doc.open();
      doc.write(html);
      doc.close();
      writtenDoc = doc;
      writtenHtml = html;
      applyTextZoom(doc);
      trace.mark('write');

      const { schedule, cancel } = makeResizeScheduler(iframe);
      // Measure after layout. Every other trigger below funnels into the same
      // scheduler, so they collapse into one measurement per frame.
      schedule();

      // ResizeObserver for body dimension changes
      if (doc.body) {
        const ro = new ResizeObserver(schedule);
        ro.observe(doc.body);

        // Parsing + subresources done. When the parser finishes async (see
        // resizeIframe's doc comment) this is the moment the content exists —
        // and the img listeners below saw none of it, since the imgs weren't
        // in the DOM yet when we queried.
        doc.defaultView?.addEventListener('load', () => {
          trace.mark('load');
          freezeAnimatedImages(doc);   // images the parser emitted after the first pass
          schedule();
        }, { once: true });

        // Animated images are frozen to their first frame as they load; see
        // freezeAnimatedImage for why.
        freezeAnimatedImages(doc);

        // Watch all images (only those the parser has emitted so far — the
        // load event above covers the rest)
        doc.querySelectorAll('img').forEach((img) => {
          if (!img.complete) {
            img.addEventListener('load', schedule, { once: true });
            img.addEventListener('error', schedule, { once: true });
          }
        });

        // MutationObserver for late DOM changes
        const mo = new MutationObserver(schedule);
        mo.observe(doc.body, { childList: true, subtree: true, attributes: true });

        // Polling fallback for the first 5s, for changes none of the observers
        // above report. Gives up early once the document has finished loading
        // and stopped growing — the common case, where the remaining ticks
        // would each re-measure (and in dark theme re-filter) for nothing.
        let polls = 0;
        let stable = 0;
        let lastH = -1;
        const poll = setInterval(() => {
          const h = resizeIframe(iframe);
          stable = h !== null && h === lastH ? stable + 1 : 0;
          lastH = h ?? -1;
          if (++polls >= 10 || (stable >= 2 && doc.readyState === 'complete')) {
            clearInterval(poll);
            // Height has stopped moving: the render is as done as it gets, so
            // this is the point where the trace is worth reading.
            trace.finish();
          }
        }, 500);

        teardownIframe = () => {
          cancel();
          ro.disconnect();
          mo.disconnect();
          clearInterval(poll);
          trace.finish();   // no-op if the poll already published it
          teardownIframe = null;
        };

        // Intercept link clicks → open in system browser
        doc.addEventListener('click', (evt) => {
          const anchor = (evt.target as Element)?.closest?.('a');
          if (anchor) {
            evt.preventDefault();
            const href = anchor.getAttribute('href');
            if (href && (href.startsWith('http://') || href.startsWith('https://') || href.startsWith('mailto:'))) {
              open(href);
            }
          }
        });

        // Forward keyboard events from iframe to parent so global handler can process them
        doc.addEventListener('keydown', (evt) => {
          // Block Tab to prevent focus escaping to titlebar
          if (evt.key === 'Tab') { evt.preventDefault(); return; }
          const forwarded = new KeyboardEvent('keydown', {
            key: evt.key, code: evt.code,
            ctrlKey: evt.ctrlKey, shiftKey: evt.shiftKey,
            altKey: evt.altKey, metaKey: evt.metaKey,
            bubbles: true, cancelable: true,
          });
          const cancelled = !document.dispatchEvent(forwarded);
          if (cancelled) evt.preventDefault();
        });

        // Ctrl+wheel over the message zooms like it does anywhere else in the window.
        doc.addEventListener('wheel', (evt) => { handleZoomWheel(evt); }, { passive: false });

        // Notify parent when iframe content gets focus
        doc.addEventListener('focus', () => onFocus?.(), true);

        // Show link URL on hover for security
        doc.addEventListener('mouseover', (evt) => {
          const anchor = (evt.target as Element)?.closest?.('a');
          if (anchor) {
            const href = anchor.getAttribute('href');
            if (href) onHoverLink?.(href);
          }
        });
        doc.addEventListener('mouseout', (evt) => {
          const anchor = (evt.target as Element)?.closest?.('a');
          if (anchor) onHoverLink?.(null);
        });
      }
    } catch { /* ignore */ }
  }

  /** The message text zoom (Ctrl with + / - / wheel), on the body so the frame is measured zoomed. */
  function applyTextZoom(doc: Document) {
    if (doc.body) doc.body.style.zoom = zoom.text === 1 ? '' : String(zoom.text);
  }

  // A zoom change re-measures the frame, smaller included.
  $effect(() => {
    void zoom.text;
    untrack(() => {
      const iframe = iframeEl;
      const doc = iframe?.contentDocument;
      if (!iframe || !doc?.body) return;
      applyTextZoom(doc);
      iframeInitialized = false;
      requestAnimationFrame(() => resizeIframe(iframe));
    });
  });

  // An iframe moved in the page (a conversation turned round) starts over with an empty document;
  // the message is written into it again and the frame sized afresh.
  let writtenDoc: Document | null = null;
  let writtenHtml = '';
  function rewriteIfReset() {
    const iframe = iframeEl;
    if (!iframe || !writtenHtml || !iframe.contentDocument || iframe.contentDocument === writtenDoc) return;
    iframeInitialized = false;
    writeIframeContent(iframe, writtenHtml);
  }

  // Write content into the iframe whenever the document or the element changes.
  // A document already written keeps the Content-Security-Policy its <meta> set:
  // document.open() reuses the same document, and a second policy only narrows
  // the first, so images allowed after the first write stayed blocked. Such a
  // frame is navigated to a fresh blank document instead, and rewriteIfReset
  // writes the new html when it loads. The element and its height stay, so the
  // card neither collapses nor moves the scroll position.
  $effect(() => {
    if (iframeEl && html) {
      onHoverLink?.(null);
      const doc = iframeEl.contentDocument;
      if (writtenDoc && doc === writtenDoc && iframeEl.contentWindow) {
        teardownIframe?.();
        writtenHtml = html;
        iframeEl.contentWindow.location.replace('about:blank');
      } else {
        iframeInitialized = false;
        writeIframeContent(iframeEl, html);
      }
    }
    return () => teardownIframe?.();
  });
</script>

<!-- allow-scripts is required for the app's own listeners (link
     interception, key forwarding, hover preview) to run at all:
     WebKitGTK blocks every listener on a script-less sandboxed
     document, parent-registered ones included. Mail's own scripts are
     blocked by the CSP that buildMailDocument emits instead — see the
     note there. Deliberately absent: allow-top-navigation,
     allow-popups, allow-forms, allow-modals. -->
<iframe
  bind:this={iframeEl}
  onload={rewriteIfReset}
  sandbox="allow-same-origin allow-scripts"
  scrolling="no"
  title={t('readingPane.emailBody')}
  class="body-iframe"
></iframe>

<style>
  .body-iframe {
    width: 100%;
    border: none;
    display: block;
  }

  @media print {
    .body-iframe {
      display: none !important;
    }
  }
</style>
