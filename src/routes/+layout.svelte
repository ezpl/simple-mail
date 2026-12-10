<script lang="ts">
  import '../app.css';
  import type { Snippet } from 'svelte';
  import { onMount } from 'svelte';
  import { loadRegional } from '$lib/regional.svelte';
  import { installZoom, zoom } from '$lib/zoom.svelte';
  import { loadFonts } from '$lib/fonts.svelte';

  interface Props {
    children: Snippet;
  }

  let { children }: Props = $props();

  onMount(() => {
    loadRegional().catch((err) => console.error('regional_settings failed:', err));
    void loadFonts();
    const removeZoom = installZoom();

    // Renderer errors into the backend log file (no devtools in a release
    // build). Best effort: never throws, never recurses.
    if (typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window) {
      import('@tauri-apps/api/core').then(({ invoke }) => {
        const send = (level: string, message: string) => {
          try { invoke('frontend_log', { level, message: message.slice(0, 4000) }).catch(() => {}); } catch { /* ignore */ }
        };
        const fmt = (e: unknown): string => e instanceof Error ? `${e.message}\n${e.stack ?? ''}` : String(e);
        window.addEventListener('error', (ev) => send('error', `uncaught: ${ev.message} @ ${ev.filename}:${ev.lineno}:${ev.colno}\n${fmt(ev.error)}`));
        window.addEventListener('unhandledrejection', (ev) => send('error', `unhandled rejection: ${fmt(ev.reason)}`));
        const origError = console.error.bind(console);
        console.error = (...args: unknown[]) => { origError(...args); send('error', args.map(fmt).join(' ')); };
        const origWarn = console.warn.bind(console);
        console.warn = (...args: unknown[]) => { origWarn(...args); send('warn', args.map(fmt).join(' ')); };
      }).catch(() => {});
    }

    let bubble: HTMLDivElement | null = null;
    let arrow: HTMLDivElement | null = null;
    let showTimeout: ReturnType<typeof setTimeout> | null = null;
    let currentTarget: Element | null = null;

    function createElements() {
      bubble = document.createElement('div');
      bubble.className = 'tooltip-bubble';
      arrow = document.createElement('div');
      arrow.className = 'tooltip-arrow';
      document.body.appendChild(bubble);
      document.body.appendChild(arrow);
    }

    function hide() {
      if (showTimeout) { clearTimeout(showTimeout); showTimeout = null; }
      bubble?.classList.remove('visible');
      arrow?.classList.remove('visible');
      currentTarget = null;
    }

    function position(target: Element) {
      if (!bubble || !arrow) return;
      const text = target.getAttribute('data-tooltip');
      if (!text) { hide(); return; }

      const placement = target.getAttribute('data-tooltip-position') || 'bottom';
      const wide = target.hasAttribute('data-tooltip-wide');
      bubble.textContent = text;
      bubble.classList.toggle('wide', wide);
      arrow.setAttribute('data-placement', placement);

      // Measure after setting text
      const rect = target.getBoundingClientRect();
      bubble.style.left = '0';
      bubble.style.top = '0';
      bubble.classList.add('visible');
      const bRect = bubble.getBoundingClientRect();
      bubble.classList.remove('visible');

      let bx: number, by: number, ax: number, ay: number;
      const gap = 8;
      // Arrow is a 0×0 div with border: 8px ⇒ 16×16 box; visible triangle is
      // 8px deep. Offsetting by halfArrow from the element edge puts the tip
      // on the edge and the base flush with the bubble (gap exactly fits).
      const halfArrow = 8;
      const arrowRatio = 0.5; // Arrow center is halfway across its base

      if (placement === 'top') {
        bx = rect.left + rect.width / 2 - bRect.width / 2;
        by = rect.top - gap - bRect.height;
        ax = rect.left + rect.width / 2 - halfArrow;
        ay = rect.top - halfArrow;
      } else if (placement === 'right') {
        bx = rect.right + gap;
        by = rect.top + rect.height / 2 - bRect.height / 2;
        ax = rect.right - halfArrow;
        ay = rect.top + rect.height / 2 - halfArrow * arrowRatio;
      } else if (placement === 'left') {
        bx = rect.left - gap - bRect.width;
        by = rect.top + rect.height / 2 - bRect.height / 2;
        ax = rect.left;
        ay = rect.top + rect.height / 2 - halfArrow * arrowRatio;
      } else if (placement === 'bottom-start') {
        bx = rect.left;
        by = rect.bottom + gap;
        ax = rect.left + 8;
        ay = rect.bottom - halfArrow;
      } else if (placement === 'bottom-end') {
        bx = rect.right - bRect.width;
        by = rect.bottom + gap;
        ax = rect.right - 8 - halfArrow * 2;
        ay = rect.bottom - halfArrow;
      } else {
        // bottom (default)
        bx = rect.left + rect.width / 2 - bRect.width / 2;
        by = rect.bottom + gap;
        ax = rect.left + rect.width / 2 - halfArrow  * arrowRatio;
        ay = rect.bottom - halfArrow;
      }

      // Clamp to viewport
      bx = Math.max(4, Math.min(bx, window.innerWidth - bRect.width - 4));
      by = Math.max(4, Math.min(by, window.innerHeight - bRect.height - 4));

      bubble.style.left = `${bx}px`;
      bubble.style.top = `${by}px`;
      arrow.style.left = `${ax}px`;
      arrow.style.top = `${ay}px`;

      bubble.classList.add('visible');
      arrow.classList.add('visible');
    }

    function onPointerEnter(e: Event) {
      const target = (e.target as Element)?.closest?.('[data-tooltip]');
      if (!target || target === currentTarget) return;
      if (!bubble) createElements();
      currentTarget = target;
      if (showTimeout) clearTimeout(showTimeout);
      showTimeout = setTimeout(() => position(target), 400);
    }

    function onPointerLeave(e: Event) {
      const target = (e.target as Element)?.closest?.('[data-tooltip]');
      if (target && target === currentTarget) hide();
    }

    document.addEventListener('pointerenter', onPointerEnter, true);
    document.addEventListener('pointerleave', onPointerLeave, true);
    document.addEventListener('pointerdown', hide, true);
    document.addEventListener('scroll', hide, true);

    return () => {
      removeZoom();
      document.removeEventListener('pointerenter', onPointerEnter, true);
      document.removeEventListener('pointerleave', onPointerLeave, true);
      document.removeEventListener('pointerdown', hide, true);
      document.removeEventListener('scroll', hide, true);
      bubble?.remove();
      arrow?.remove();
    };
  });
</script>

{@render children()}
{#if zoom.flash}
  {#key zoom.flash}<div class="zoom-flash" role="status">{zoom.flash}</div>{/key}
{/if}

<style>
  .zoom-flash {
    position: fixed;
    top: 50%;
    left: 50%;
    transform: translate(-50%, -50%);
    z-index: 10000;
    padding: 6px 14px;
    font-size: 15px;
    color: var(--text-primary);
    background: var(--bg-primary);
    border: 1px solid var(--border);
    border-radius: 8px;
    box-shadow: 0 4px 16px rgba(0, 0, 0, 0.18);
    pointer-events: none;
    animation: zoom-flash-fade 1.2s ease-out forwards;
  }

  @keyframes zoom-flash-fade {
    0%, 60% { opacity: 1; }
    100% { opacity: 0; }
  }
</style>
