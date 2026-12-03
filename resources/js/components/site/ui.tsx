import { Link } from '@inertiajs/react';
import type { CSSProperties, ReactNode } from 'react';

export const cx = (...c: (string | false | null | undefined)[]) => c.filter(Boolean).join(' ');

/** 99.75rem content column used by every Figma section. */
export function Container({ className, children }: { className?: string; children: ReactNode }) {
    return (
        <div className={cx('mx-auto w-[calc(100dvw-2rem)] max-w-[99.75rem] lg:w-[83.33dvw]', className)}>
            {children}
        </div>
    );
}

export const type = {
    display: 'font-display text-[clamp(2.75rem,calc(0.375rem+4.896dvw),6.25rem)] leading-[1.2] capitalize',
    display2: 'font-display text-[clamp(2.375rem,calc(0.375rem+4.583dvw),5.875rem)] leading-[1.277]',
    h1: 'font-display text-[clamp(2.125rem,calc(0.25rem+3.542dvw),4.5rem)] leading-[1.375] capitalize',
    h4: 'font-display text-[clamp(1.5rem,calc(0.5rem+1.875dvw),2.75rem)] leading-[1.364]',
    h5: 'font-display text-[clamp(1.25rem,calc(0.5rem+1.25dvw),2rem)] leading-[1.375]',
    h6: 'font-display text-[clamp(1.25rem,calc(0.5rem+0.833dvw),1.5rem)] leading-[1.375]',
    body: 'font-body text-[clamp(1.25rem,calc(1rem+0.3125dvw),1.5rem)] leading-[1.4]',
    button: 'font-display text-[clamp(1.125rem,calc(0.75rem+0.625dvw),1.5rem)] leading-[1.375]',
};

/** Small DM Serif label above section titles ("Escritório", "Equipe", ...). */
export function Eyebrow({ children, className }: { children: ReactNode; className?: string }) {
    return <p className={cx(type.h6, className)}>{children}</p>;
}

type ButtonProps = {
    href: string;
    children: ReactNode;
    variant?: 'gold' | 'navy';
    wide?: boolean;
    className?: string;
};

/** Flat rectangular CTA (gold "Agende uma Conversa", navy "Detalhes"). */
export function Button({ href, children, variant = 'gold', wide, className }: ButtonProps) {
    return (
        <Link
            href={href}
            className={cx(
                type.button,
                'inline-flex items-center justify-center transition-opacity hover:opacity-90 focus-visible:outline-2 focus-visible:outline-offset-2',
                variant === 'gold'
                    ? 'bg-gold px-5 py-2.5 text-ink-strong focus-visible:outline-navy'
                    : 'bg-navy p-2.5 text-white focus-visible:outline-navy',
                wide && 'w-[clamp(7.5rem,13.021dvw,15.625rem)] max-w-full',
                className,
            )}
        >
            {children}
        </Link>
    );
}

type CropProps = {
    src: string;
    alt: string;
    /** Visible frame (the Figma mask) in px: [width, height]. */
    frame: [number, number];
    /** Image box relative to the frame in px: [offsetX, offsetY, width, height] (Figma mask-position + image size). */
    crop: [number, number, number, number];
    /** Figma rotate(180)+scaleY(-1): horizontal mirror. */
    flip?: boolean;
    className?: string;
    style?: CSSProperties;
};

/** Reproduces a Figma "Mask group": an image cropped to a (rounded) frame. */
export function CroppedImage({ src, alt, frame: [fw, fh], crop: [x, y, w, h], flip, className, style }: CropProps) {
    return (
        <div
            className={cx('relative w-full min-w-0 max-w-full overflow-hidden', className)}
            style={{ aspectRatio: `${fw} / ${fh}`, maxWidth: `${fw / 16}rem`, ...style }}
        >
            <img
                src={src}
                alt={alt}
                loading="lazy"
                className="pointer-events-none absolute max-w-none object-cover"
                style={{
                    left: `${(-x / fw) * 100}%`,
                    top: `${(-y / fh) * 100}%`,
                    width: `${(w / fw) * 100}%`,
                    height: `${(h / fh) * 100}%`,
                    transform: flip ? 'scaleX(-1)' : undefined,
                }}
            />
        </div>
    );
}

/** Figma vector line exported as SVG; keeps the export's intrinsic size. */
export function Line({ src, className }: { src: string; className?: string }) {
    return <img src={src} alt="" aria-hidden className={cx('block max-w-full', className)} />;
}
