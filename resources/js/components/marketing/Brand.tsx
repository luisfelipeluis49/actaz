import { Link } from '@inertiajs/react';

import { ActazMark } from '../brand/ActazMark';
import { cn } from '../ui';

/** "Acta" in the text colour and the Z in the brand green (#8EE6A8 on dark, #1F8A50 on light). */
export function Wordmark({ tone = 'dark', className }: { tone?: 'dark' | 'light'; className?: string }) {
    return (
        <span className={cn('font-bold tracking-[-0.045em]', className)}>
            Acta<span className={tone === 'dark' ? 'text-(--mk-z-dark)' : 'text-(--mk-z-light)'}>Z</span>
        </span>
    );
}

/** The balance mark plus the wordmark, for a dark surface. */
export function BrandLockup({
    markWidth = 52,
    wordClassName = 'text-[26px]',
}: {
    markWidth?: number;
    wordClassName?: string;
}) {
    return (
        <span className="flex items-center gap-2.5 text-white">
            <ActazMark tone="dark" width={markWidth} />
            <Wordmark tone="dark" className={cn('leading-none', wordClassName)} />
        </span>
    );
}

type BrandProps = { current?: boolean; onNavigate?: () => void };

/** Logo link to the home page. */
export function Brand({ current, onNavigate }: BrandProps) {
    return (
        <Link
            href="/"
            onClick={onNavigate}
            aria-label="ActaZ, página inicial"
            aria-current={current ? 'page' : undefined}
            className="rounded-md no-underline"
        >
            <BrandLockup />
        </Link>
    );
}
