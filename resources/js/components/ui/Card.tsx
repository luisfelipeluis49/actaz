import type { HTMLAttributes, ReactNode } from 'react';

import { cn } from './cn';
import { GlassSurface } from './GlassSurface';

export type CardProps = HTMLAttributes<HTMLElement> & {
    /** `solid` (default) for content. `glass` ONLY for KPI/hero chrome cards. */
    surface?: 'solid' | 'glass';
    as?: 'div' | 'section' | 'article';
    children?: ReactNode;
};

export function Card({ surface = 'solid', as = 'div', className, children, ...rest }: CardProps) {
    if (surface === 'glass') {
        return (
            <GlassSurface
                {...rest}
                level="frosted"
                as={as === 'article' ? 'section' : as}
                radius={12}
                className={cn('rounded-card', className)}
            >
                {children}
            </GlassSurface>
        );
    }
    const Component = as;
    return (
        <Component
            {...rest}
            data-surface="solid"
            className={cn('rounded-card border border-border bg-surface text-foreground shadow-elev-1', className)}
        >
            {children}
        </Component>
    );
}

export function CardHeader({ className, ...rest }: HTMLAttributes<HTMLDivElement>) {
    return <div {...rest} className={cn('flex flex-col gap-1 px-5 pt-5', className)} />;
}

/** Card heading in the editorial serif. Pick the level that fits the page outline. */
export function CardTitle({
    as: Heading = 'h3',
    className,
    ...rest
}: HTMLAttributes<HTMLHeadingElement> & { as?: 'h2' | 'h3' | 'h4' }) {
    return <Heading {...rest} className={cn('font-serif text-xl leading-tight text-foreground', className)} />;
}

export function CardDescription({ className, ...rest }: HTMLAttributes<HTMLParagraphElement>) {
    return <p {...rest} className={cn('text-sm text-foreground-muted', className)} />;
}

export function CardContent({ className, ...rest }: HTMLAttributes<HTMLDivElement>) {
    return <div {...rest} className={cn('px-5 py-4', className)} />;
}

export function CardFooter({ className, ...rest }: HTMLAttributes<HTMLDivElement>) {
    return <div {...rest} className={cn('flex items-center gap-2 border-t border-border px-5 py-3', className)} />;
}
