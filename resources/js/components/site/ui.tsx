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
    display:
        'font-display capitalize text-5xl leading-[1.15] md:text-7xl xl:text-[clamp(3.438rem,5.208dvw,6.25rem)] xl:leading-[7.5rem]',
    display2:
        'font-display text-5xl leading-tight md:text-7xl xl:text-[clamp(3.231rem,4.896dvw,5.875rem)] xl:leading-[7.5rem]',
    h1: 'font-display capitalize text-4xl leading-tight md:text-5xl xl:text-[clamp(2.475rem,3.75dvw,4.5rem)] xl:leading-normal',
    h4: 'font-display text-3xl leading-tight xl:text-[clamp(1.513rem,2.292dvw,2.75rem)] xl:leading-normal',
    h5: 'font-display text-2xl xl:text-[clamp(1.1rem,1.667dvw,2rem)]',
    h6: 'font-display text-xl xl:text-2xl',
    body: 'font-body text-base xl:text-lg',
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
                'inline-flex items-center justify-center font-display text-xl text-white transition-opacity hover:opacity-90 focus-visible:outline-2 focus-visible:outline-offset-2 xl:text-2xl',
                variant === 'gold'
                    ? 'bg-gold px-5 py-2.5 focus-visible:outline-gold'
                    : 'bg-navy p-2.5 focus-visible:outline-navy',
                wide && 'w-[13.02dvw]',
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
            style={{ aspectRatio: `${fw} / ${fh}`, maxWidth: fw, ...style }}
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
