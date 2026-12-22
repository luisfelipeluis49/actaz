import {
    type ButtonHTMLAttributes,
    type ReactNode,
    type Ref,
    type RefObject,
    useEffect,
    useLayoutEffect,
    useRef,
} from 'react';

import { closeRoom, makeRoom } from '../motion/flow';
import { Swap } from '../motion/Swap';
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
    primary: 'ax-pill-tinted text-primary-foreground',
    secondary: 'ax-pill-clear text-foreground',
    ghost: 'text-foreground hover:bg-foreground/8',
    danger: 'ax-pill-danger text-danger-foreground',
    glass: 'ax-glass text-foreground hover:bg-surface/40',
};

const SIZES: Record<ButtonSize, string> = {
    sm: 'h-8 gap-1.5 px-3.5 text-[0.8125rem]',
    md: 'h-10 gap-2 px-4.5 text-sm',
    lg: 'h-12 gap-2 px-6 text-base',
};

export const buttonBase =
    'ax-focus-ring inline-flex shrink-0 cursor-pointer items-center justify-center rounded-pill font-medium whitespace-nowrap transition duration-150 ease-standard disabled:cursor-not-allowed disabled:opacity-55 aria-busy:cursor-progress';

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

/** The icon or the spinner before the label. One that appears later opens its own room, so the label slides. */
function LeadingSlot({
    settled,
    loading,
    children,
}: {
    settled: RefObject<boolean>;
    loading: boolean;
    children: ReactNode;
}) {
    const ref = useRef<HTMLSpanElement>(null);
    useLayoutEffect(() => {
        const slot = ref.current;
        if (!slot) return undefined;
        if (settled.current) makeRoom(slot, 'inline');
        return () => closeRoom(slot, 'inline');
    }, [settled]);
    return (
        <span ref={ref} className="inline-flex shrink-0">
            <Swap value={loading}>{children}</Swap>
        </span>
    );
}

/** What the button shows: a new label takes the place of the old one and the button follows its width. */
function Face({
    loading,
    leadingIcon,
    children,
}: Pick<ButtonProps, 'leadingIcon' | 'children'> & { loading: boolean }) {
    const settled = useRef(false);
    useEffect(() => {
        settled.current = true;
    }, []);
    const leading = loading ? <Spinner /> : leadingIcon;
    return (
        <>
            {leading && (
                <LeadingSlot settled={settled} loading={loading}>
                    {leading}
                </LeadingSlot>
            )}
            {typeof children === 'string' ? <Swap value={children}>{children}</Swap> : children}
        </>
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
            <Face loading={loading} leadingIcon={leadingIcon}>
                {children}
            </Face>
            {loading && <span className="sr-only">{loadingLabel}</span>}
        </button>
    );
}
