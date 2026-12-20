import type { ElementType, HTMLAttributes, ReactNode, Ref } from 'react';

import { cn } from './cn';

type GlassElement = 'div' | 'aside' | 'header' | 'nav' | 'section' | 'footer' | 'dialog';

/** `frosted` (default) for most chrome, `clear` for hero/KPI cards, `none` for a solid surface. */
export type GlassLevel = 'none' | 'frosted' | 'clear';

/**
 * How the material is drawn: `css` is backdrop blur plus the highlight layers; `solid` and
 * `solid-contrast` are opaque. Reduced transparency, more contrast, forced colors and missing
 * `backdrop-filter` switch to the opaque looks in CSS (resources/css/app.css), so they apply
 * before hydration and without JavaScript.
 */
export type GlassMode = 'css' | 'solid' | 'solid-contrast';

export type GlassSurfaceProps = HTMLAttributes<HTMLElement> & {
    level?: GlassLevel;
    as?: GlassElement;
    /** Kept for API compatibility; the corner radius comes from the `rounded-*` class. */
    radius?: number;
    ref?: Ref<HTMLElement>;
    children?: ReactNode;
};

/** The mode a surface of this level starts in; media queries in CSS may still make it opaque. */
export function glassModeFor(level: GlassLevel): GlassMode {
    return level === 'none' ? 'solid' : 'css';
}

/**
 * CSS-only glass material for app chrome surfaces: popovers, dialogs, tabs, toasts and KPI hero
 * cards. Controls (buttons, menus, search) use the vendored Liquid Glass kit in
 * components/liquid-glass, the only WebGL engine on a page. Never for tables, dense forms, legal
 * text, calculators, document viewers or long scrolling lists (see design-system.md).
 */
export function GlassSurface({
    level = 'frosted',
    as = 'div',
    radius: _radius,
    className,
    children,
    ...rest
}: GlassSurfaceProps) {
    const Component = as as ElementType;
    return (
        <Component
            {...rest}
            data-glass={level}
            data-glass-mode={glassModeFor(level)}
            className={cn('ax-glass', className)}
        >
            {children}
        </Component>
    );
}
