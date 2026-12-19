import { type ElementType, type HTMLAttributes, type ReactNode, type Ref, useRef } from 'react';

import {
    CLEAR_STRENGTH,
    FROSTED_STRENGTH,
    type GlassLevel,
    type GlassMode,
    useGlassCanvas,
    useGlassCapability,
} from '../../lib/liquid-glass';
import { cn } from './cn';

type GlassElement = 'div' | 'aside' | 'header' | 'nav' | 'section' | 'footer' | 'dialog';

export type GlassSurfaceProps = HTMLAttributes<HTMLElement> & {
    /** `frosted` (default) for most chrome, `clear` for hero/KPI cards, `none` for a solid surface. */
    level?: GlassLevel;
    as?: GlassElement;
    /** Corner radius in CSS px, used by the WebGL2 optics layer (match the rounded-* class). */
    radius?: number;
    ref?: Ref<HTMLElement>;
    children?: ReactNode;
};

function effectiveMode(mode: GlassMode, granted: boolean): GlassMode {
    return mode === 'webgl' && !granted ? 'css' : mode;
}

/**
 * Liquid-glass material for app chrome ONLY: sidebar, topbar, command search, tabs, dialogs,
 * toasts, popovers and KPI hero cards. Never for tables, dense forms, legal text, calculators,
 * document viewers or long scrolling lists: those use solid surfaces (see design-system.md).
 * Falls back to CSS backdrop-filter, then to a solid surface, per lib/liquid-glass.
 */
export function GlassSurface({
    level = 'frosted',
    as = 'div',
    radius = 16,
    className,
    children,
    ...rest
}: GlassSurfaceProps) {
    const capability = useGlassCapability(level);
    const canvasRef = useRef<HTMLCanvasElement>(null);
    const wantsWebgl = capability.mode === 'webgl';
    const granted = useGlassCanvas(canvasRef, wantsWebgl, {
        radius,
        strength: level === 'clear' ? CLEAR_STRENGTH : FROSTED_STRENGTH,
        animate: capability.animate,
    });
    const Component = as as ElementType;
    return (
        <Component
            {...rest}
            data-glass={level}
            data-glass-mode={effectiveMode(capability.mode, granted)}
            className={cn('ax-glass', className)}
        >
            {wantsWebgl && <canvas ref={canvasRef} aria-hidden="true" className="ax-glass-canvas" hidden={!granted} />}
            {children}
        </Component>
    );
}
