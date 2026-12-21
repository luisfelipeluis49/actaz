import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { cn } from '../ui';
import { DEMO_HREF, DEMO_LABEL } from './content';
import type { FaqItem } from './types';

/** Centered page column with the site's gutters (canvas `.wrap`). */
export function Wrap({ className, children }: { className?: string; children: ReactNode }) {
    return <div className={cn('mk-wrap', className)}>{children}</div>;
}

type ButtonKind = 'lime' | 'floresta' | 'ghost' | 'outline-lime' | 'outline';

const BUTTON_CLASS: Record<ButtonKind, string> = {
    lime: 'mk-btn mk-btn-lime',
    floresta: 'mk-btn mk-btn-floresta',
    ghost: 'mk-btn-ghost',
    'outline-lime': 'mk-btn-outline-lime',
    outline: 'mk-btn-outline',
};

type LinkButtonProps = { href: string; kind?: ButtonKind; className?: string; children: ReactNode };

/** Pill-shaped link styled as a button; Lima always carries Tinta text (12.5:1). */
export function LinkButton({ href, kind = 'lime', className, children }: LinkButtonProps) {
    return (
        <Link href={href} className={cn(BUTTON_CLASS[kind], className)}>
            {children}
        </Link>
    );
}

export function DemoButton({ kind = 'lime', label = DEMO_LABEL }: { kind?: ButtonKind; label?: string }) {
    return (
        <LinkButton href={DEMO_HREF} kind={kind}>
            {label}
        </LinkButton>
    );
}

export type PillTone = 'fatal' | 'warn' | 'ok' | 'info' | 'gold' | 'ink';

/** Status pill: fatal / atenção / cumprido / info colours of the brand. */
export function Pill({ tone, children }: { tone: PillTone; children: ReactNode }) {
    return <span className={cn('mk-pill', `mk-pill-${tone}`)}>{children}</span>;
}

/** Decorative 24x24 stroke icon from an SVG path (the mark's meaning is always in adjacent text). */
export function Icon({
    d,
    size = 24,
    stroke = 1.6,
    className,
}: {
    d: string;
    size?: number;
    stroke?: number;
    className?: string;
}) {
    return (
        <svg
            aria-hidden="true"
            width={size}
            height={size}
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth={stroke}
            strokeLinecap="round"
            strokeLinejoin="round"
            className={cn('shrink-0', className)}
        >
            <path d={d} />
        </svg>
    );
}

export const CHECK_PATH = 'M5 12l5 5L20 7';

type PhotoProps = {
    src: string;
    alt: string;
    width: number;
    height: number;
    className?: string;
    eager?: boolean;
    /** Rendered width, so the browser picks the 800px or the 1600px AVIF. */
    sizes?: string;
};

const PHOTO_SIZES = '(min-width: 1024px) 50vw, 100vw';

/** Photo as AVIF (two widths) with the WebP as fallback; intrinsic size, lazy and async-decoded. */
export function Photo({ src, alt, width, height, className, eager, sizes = PHOTO_SIZES }: PhotoProps) {
    const base = `/images/marketing/${src}`;
    return (
        <picture className="contents">
            <source type="image/avif" srcSet={`${base}-800.avif 800w, ${base}-1600.avif 1600w`} sizes={sizes} />
            <img
                src={`${base}.webp`}
                alt={alt}
                width={width}
                height={height}
                loading={eager ? 'eager' : 'lazy'}
                decoding="async"
                className={className}
            />
        </picture>
    );
}

/** Heading on the left, supporting paragraph on the right (canvas section intros). */
export function SectionIntro({ id, title, lead, dark }: { id: string; title: string; lead?: string; dark?: boolean }) {
    return (
        <div className="flex flex-wrap items-end gap-x-20 gap-y-6">
            <h2 id={id} className="mk-h mk-h2 m-0 flex-[1_1_560px]">
                {title}
            </h2>
            {lead && <p className={cn('mk-lead m-0 flex-[1_1_320px]', dark && 'mk-lead-dark')}>{lead}</p>}
        </div>
    );
}

/** Accessible FAQ with native disclosure widgets; the same items feed the FAQPage JSON-LD. */
export function FaqList({ items }: { items: FaqItem[] }) {
    return (
        <div className="flex flex-col">
            {items.map((item) => (
                <details key={item.question} className="mk-faq border-t border-(--mk-border) py-5">
                    <summary className="flex min-h-7 cursor-pointer list-none items-start justify-between gap-4 text-xl font-medium">
                        <span>{item.question}</span>
                        <span
                            aria-hidden="true"
                            className="mk-faq-plus ax-motion mt-0.5 text-2xl leading-none text-(--mk-link) transition-transform"
                        >
                            +
                        </span>
                    </summary>
                    <p className="m-0 mt-3 max-w-2xl text-(--mk-muted)">{item.answer}</p>
                </details>
            ))}
        </div>
    );
}

export function FaqSection({ items }: { items: FaqItem[] }) {
    return (
        <section aria-labelledby="faq" className="pb-20 lg:pb-36">
            <Wrap className="flex flex-wrap gap-14">
                <h2 id="faq" className="mk-h mk-h2-sm m-0 flex-[1_1_300px]">
                    Perguntas frequentes
                </h2>
                <div className="flex-[2_1_560px]">
                    <FaqList items={items} />
                </div>
            </Wrap>
        </section>
    );
}

type CtaBandProps = { id: string; band: string; title: string; text?: string; label?: string };

/** Closing photo band with the demo call to action (all CTAs go to /contato). */
export function CtaBand({ id, band, title, text, label }: CtaBandProps) {
    return (
        <section aria-labelledby={id} className={cn('mk-photo py-20 lg:py-36 text-(--mk-salvia)', band)}>
            <Wrap className="flex flex-col items-start gap-6">
                <h2
                    id={id}
                    className="mk-h m-0 max-w-3xl text-[clamp(40px,5vw,72px)] leading-[1.02] tracking-[-0.04em]"
                >
                    {title}
                </h2>
                {text && <p className="m-0 max-w-lg text-[19px] text-(--mk-muted-dark)">{text}</p>}
                <DemoButton label={label} />
            </Wrap>
        </section>
    );
}

/** Large label + optional list of check items used by several dark and light sections. */
export function CheckList({ items, dark }: { items: ReactNode[]; dark?: boolean }) {
    return (
        <ul className="m-0 flex list-none flex-col gap-3 p-0">
            {items.map((item, index) => (
                <li key={index} className="flex gap-3">
                    <Icon
                        d={CHECK_PATH}
                        size={18}
                        stroke={2}
                        className={cn('mt-1', dark ? 'text-(--mk-lime)' : 'text-[#3f6212]')}
                    />
                    <span>{item}</span>
                </li>
            ))}
        </ul>
    );
}
