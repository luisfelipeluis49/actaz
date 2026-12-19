import { type RefObject, useEffect, useState } from 'react';

import {
    type GlassCapability,
    type GlassLevel,
    readGlassEnvironment,
    resolveGlassMode,
    SSR_GLASS_ENVIRONMENT,
    watchGlassEnvironment,
} from './capabilities';
import { type GlassSlot, getGlassManager } from './manager';

/** Turns the WebGL2 layer off app-wide (CSS glass stays). Set before surfaces mount. */
export const glassSettings = { webglDisabled: false };

function liveCapability(level: GlassLevel): GlassCapability {
    const manager = getGlassManager();
    const webgl2 = !glassSettings.webglDisabled && manager.available();
    return resolveGlassMode(level, readGlassEnvironment(window, webgl2, glassSettings.webglDisabled));
}

/**
 * The capability for a glass level. The first render matches the server (CSS glass, static);
 * the live value follows the media queries and a lost WebGL2 context.
 */
export function useGlassCapability(level: GlassLevel): GlassCapability {
    const [capability, setCapability] = useState(() => resolveGlassMode(level, SSR_GLASS_ENVIRONMENT));
    useEffect(() => {
        if (typeof window === 'undefined') return undefined;
        const update = () => setCapability(liveCapability(level));
        update();
        const stopMedia = watchGlassEnvironment(window, update);
        const stopLoss = getGlassManager().subscribe(update);
        return () => {
            stopMedia();
            stopLoss();
        };
    }, [level]);
    return capability;
}

type CanvasOptions = { radius: number; strength: number; animate: boolean };

function isDark(): boolean {
    return document.documentElement.getAttribute('data-theme') === 'dark';
}

function paint(slot: GlassSlot, canvas: HTMLCanvasElement, o: CanvasOptions, light: { x: number; y: number }) {
    const box = canvas.getBoundingClientRect();
    if (box.width < 1 || box.height < 1) return;
    slot.render(canvas, {
        width: box.width,
        height: box.height,
        devicePixelRatio: Math.min(window.devicePixelRatio || 1, 2),
        radius: o.radius,
        strength: o.strength,
        dark: isDark(),
        light,
    });
}

function trackPointer(canvas: HTMLCanvasElement, repaint: (light: { x: number; y: number }) => void): () => void {
    let frame = 0;
    const host = canvas.parentElement;
    const onMove = (event: PointerEvent) => {
        const box = canvas.getBoundingClientRect();
        const light = { x: (event.clientX - box.left) / box.width, y: (event.clientY - box.top) / box.height };
        cancelAnimationFrame(frame);
        frame = requestAnimationFrame(() => repaint(light));
    };
    host?.addEventListener('pointermove', onMove);
    return () => {
        cancelAnimationFrame(frame);
        host?.removeEventListener('pointermove', onMove);
    };
}

/**
 * Draws the optics layer into `ref` while the surface holds a budget slot. Static (one paint per
 * resize or theme change); follows the pointer only when `animate` (never under reduced motion).
 * Returns false when no slot was granted, so the surface stays on CSS glass.
 */
export function useGlassCanvas(ref: RefObject<HTMLCanvasElement | null>, enabled: boolean, o: CanvasOptions) {
    const [granted, setGranted] = useState(false);
    const { radius, strength, animate } = o;
    useEffect(() => {
        const canvas = ref.current;
        const slot = enabled && canvas ? getGlassManager().acquire() : null;
        setGranted(slot !== null);
        if (!slot || !canvas) return undefined;
        const options = { radius, strength, animate };
        const repaint = (light = { x: 0.3, y: 0 }) => paint(slot, canvas, options, light);
        const resize = new ResizeObserver(() => repaint());
        resize.observe(canvas);
        const theme = new MutationObserver(() => repaint());
        theme.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
        const stopPointer = animate ? trackPointer(canvas, repaint) : () => undefined;
        return () => {
            resize.disconnect();
            theme.disconnect();
            stopPointer();
            slot.release();
        };
    }, [ref, enabled, radius, strength, animate]);
    return granted;
}
