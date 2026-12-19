import type { ButtonHTMLAttributes, ReactNode, Ref } from 'react';

import { cn } from './cn';

export type ButtonVariant = 'primary' | 'secondary' | 'ghost' | 'danger' | 'glass';
export type ButtonSize = 'sm' | 'md' | 'lg';

export type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & {
    variant?: ButtonVariant;
    size?: ButtonSize;
    /** Shows a spinner, sets `aria-busy` and blocks clicks while keeping the button focusable. */
    loading?: boolean;
    /** Screen-reader text while loading (default "Carregando"). */
    loadingLabel?: string;
    leadingIcon?: ReactNode;
    ref?: Ref<HTMLButtonElement>;
};

const VARIANTS: Record<ButtonVariant, string> = {
    primary: 'bg-primary text-primary-foreground hover:bg-primary-hover shadow-elev-1',
    secondary: 'border border-border-strong bg-surface text-foreground hover:bg-surface-subtle',
    ghost: 'text-foreground hover:bg-surface-subtle',
    danger: 'bg-danger text-danger-foreground hover:opacity-90 shadow-elev-1',
    glass: 'ax-glass text-foreground hover:bg-surface/40',
};

const SIZES: Record<ButtonSize, string> = {
    sm: 'h-8 gap-1.5 px-3 text-sm',
    md: 'h-10 gap-2 px-4 text-sm',
    lg: 'h-12 gap-2 px-5 text-base',
};

export const buttonBase =
    'ax-focus-ring inline-flex shrink-0 items-center justify-center rounded-control font-medium transition-colors duration-150 ease-standard disabled:cursor-not-allowed disabled:opacity-55 aria-busy:cursor-progress';

export function buttonClasses(variant: ButtonVariant = 'primary', size: ButtonSize = 'md', className?: string) {
    return cn(buttonBase, VARIANTS[variant], SIZES[size], className);
}

export function Spinner({ className }: { className?: string }) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className={cn('ax-motion size-4 animate-spin', className)}
            fill="none"
        >
            <circle cx="12" cy="12" r="9" stroke="currentColor" strokeOpacity="0.25" strokeWidth="3" />
            <path d="M21 12a9 9 0 0 0-9-9" stroke="currentColor" strokeWidth="3" strokeLinecap="round" />
        </svg>
    );
}

/** Button with variants, sizes, a loading state and a visible focus ring. Defaults to `type="button"`. */
export function Button(props: ButtonProps) {
    const {
        variant = 'primary',
        size = 'md',
        loading = false,
        loadingLabel = 'Carregando',
        leadingIcon,
        ...rest
    } = props;
    const { className, children, type = 'button', onClick, ...native } = rest;
    return (
        <button
            {...native}
            type={type}
            aria-busy={loading || undefined}
            data-variant={variant}
            data-glass={variant === 'glass' ? 'frosted' : undefined}
            data-glass-mode={variant === 'glass' ? 'css' : undefined}
            onClick={loading ? (event) => event.preventDefault() : onClick}
            className={buttonClasses(variant, size, className)}
        >
            {loading ? <Spinner /> : leadingIcon}
            {children}
            {loading && <span className="sr-only">{loadingLabel}</span>}
        </button>
    );
}
