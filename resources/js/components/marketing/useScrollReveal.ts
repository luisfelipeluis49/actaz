import { type RefObject, useEffect } from 'react';

/** Blocks that fade up as they scroll into view: the direct children of each section's column. */
const TARGETS = 'section > .mk-wrap > *, section > .mk-wrap > ul > li';
const SKIP = '.mk-rise, .mk-toast, .sr-only';
const STAGGER_MS = 70;
const MAX_STAGGER = 4;

function prepare(element: HTMLElement, viewport: number): boolean {
    if (element.matches(SKIP) || element.getBoundingClientRect().top < viewport * 0.9) return false;
    const index = Array.from(element.parentElement?.children ?? []).indexOf(element);
    element.style.transitionDelay = `${Math.min(index, MAX_STAGGER) * STAGGER_MS}ms`;
    element.classList.add('mk-reveal');
    return true;
}

/**
 * Scroll-in animation for the marketing pages. Runs only in the browser, after hydration, and only
 * on blocks that start below the fold, so server-rendered and no-JS pages stay fully visible.
 * Does nothing when the visitor asks for reduced motion.
 */
export function useScrollReveal(rootRef: RefObject<HTMLElement | null>, url: string) {
    useEffect(() => {
        const root = rootRef.current;
        if (!root || typeof IntersectionObserver === 'undefined') return undefined;
        if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return undefined;
        const observer = new IntersectionObserver(
            (entries) => {
                for (const entry of entries) {
                    if (!entry.isIntersecting) continue;
                    entry.target.classList.add('is-in');
                    observer.unobserve(entry.target);
                }
            },
            { rootMargin: '0px 0px -8% 0px' },
        );
        const targets = Array.from(root.querySelectorAll<HTMLElement>(TARGETS));
        for (const element of targets) if (prepare(element, window.innerHeight)) observer.observe(element);
        return () => {
            observer.disconnect();
            for (const element of targets) element.classList.remove('mk-reveal', 'is-in');
        };
    }, [rootRef, url]);
}
