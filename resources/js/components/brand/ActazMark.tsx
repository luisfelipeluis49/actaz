import { useId } from 'react';

/**
 * The ActaZ symbol (#379): a balance of justice drawn from the letters A and Z. Vector redraw of the
 * owner's logo. `full` has both pans; `core` drops them for 48 px and below (icons, favicon).
 * `tone`: `light` is the original forest-to-green gradient for light backgrounds, `dark` a brighter
 * gradient that stays visible on the dark theme, `white` a solid mark for coloured tiles.
 */
export type ActazMarkProps = {
    variant?: 'full' | 'core';
    tone?: 'light' | 'dark' | 'white' | 'auto';
    width?: number | string;
    className?: string;
    /** Accessible name; omit when the mark sits next to the word "ActaZ". */
    title?: string;
};

const GRADIENTS = {
    light: ['#0b3324', '#45d882'],
    dark: ['#3fbf78', '#b8f5a0'],
    white: ['#ffffff', '#ffffff'],
} as const;

const SHAPES = [
    'M512 331 511.5 406 434.6 563.1 369.3 622.6Z',
    'M512 331 575.2 459.2 549 482.7 511.5 406Z',
    'M595.5 501.4 659.5 632 622.2 632 569.7 524.8Z',
    'M666.4 376 709.4 376 393.7 663 350.7 663Z',
    'M350.5 663 672.5 663 687.5 693 335.5 693Z',
];

function Gradient({ id, tone }: { id: string; tone: keyof typeof GRADIENTS }) {
    const [from, to] = GRADIENTS[tone];
    return (
        <linearGradient id={id} gradientUnits="userSpaceOnUse" x1="300" y1="0" x2="725" y2="0">
            <stop offset="0" stopColor={from} />
            <stop offset="1" stopColor={to} />
        </linearGradient>
    );
}

function Pans({ paint }: { paint: string }) {
    return (
        <>
            <rect x="257" y="509" width="126" height="14" rx="7" fill={paint} />
            <rect x="640" y="509" width="126" height="14" rx="7" fill={paint} />
            <g fill="none" stroke={paint}>
                <path d="M262 512 320 384 378 512M645 512 703 384 761 512" strokeWidth="11" strokeLinecap="round" />
                <path d="M263 522A57 31 0 0 0 377 522M646 522A57 31 0 0 0 760 522" strokeWidth="13" />
            </g>
        </>
    );
}

function MarkBody({ id, tone, full }: { id: string; tone: keyof typeof GRADIENTS; full: boolean }) {
    const paint = `url(#${id}-g)`;
    return (
        <>
            <defs>
                <Gradient id={`${id}-g`} tone={tone} />
                <mask id={`${id}-m`} maskUnits="userSpaceOnUse" x="250" y="322" width="525" height="378">
                    <rect x="250" y="322" width="525" height="378" fill="#fff" />
                    <circle cx="512" cy="377" r={full ? 8 : 11} fill="#000" />
                </mask>
            </defs>
            <g fill={paint} mask={`url(#${id}-m)`}>
                {full ? (
                    <rect x="305" y="365" width="414" height="23" rx="11.5" />
                ) : (
                    <rect x="328" y="363" width="370" height="27" rx="13.5" />
                )}
                {SHAPES.map((d) => (
                    <path key={d} d={d} />
                ))}
            </g>
            {full && <Pans paint={paint} />}
        </>
    );
}

function Svg({
    tone,
    full,
    width,
    className,
    title,
}: { tone: keyof typeof GRADIENTS; full: boolean } & ActazMarkProps) {
    const id = useId().replace(/:/g, '');
    return (
        <svg
            viewBox={full ? '250 322 525 378' : '322 322 380 378'}
            width={width}
            className={className}
            role={title ? 'img' : undefined}
            aria-label={title}
            aria-hidden={title ? undefined : true}
            focusable="false"
        >
            <MarkBody id={id} tone={tone} full={full} />
        </svg>
    );
}

/** `tone="auto"` renders both gradients and lets the theme pick (`dark:` follows `data-theme`). */
export function ActazMark({ variant = 'full', tone = 'auto', ...rest }: ActazMarkProps) {
    const full = variant === 'full';
    if (tone !== 'auto') {
        return <Svg tone={tone} full={full} {...rest} />;
    }
    const { className = '', ...svgProps } = rest;
    return (
        <>
            <Svg tone="light" full={full} {...svgProps} className={`${className} dark:hidden`} />
            <Svg tone="dark" full={full} {...svgProps} className={`${className} hidden dark:block`} />
        </>
    );
}

/** The wordmark: "Acta" in the text colour and the Z in the brand green. */
export function ActazWordmark({ className = '' }: { className?: string }) {
    return (
        <span className={`font-semibold tracking-tight ${className}`}>
            Acta<span className="text-brand-z">Z</span>
        </span>
    );
}
