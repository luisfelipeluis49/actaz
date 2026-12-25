import demoLogo from '../../../images/site/logo.png';
import { usePublicSite } from './publicSite';
import { cx } from './ui';

/** The initials of the firm in the colours of its theme: the mark of a firm that has uploaded no logo. */
function Initials({ initials, className }: { initials: string; className: string }) {
    return (
        <span
            aria-hidden
            className={cx(
                'inline-flex aspect-square shrink-0 items-center justify-center rounded-[0.375rem] border border-gold-on-navy font-display text-white',
                className,
            )}
        >
            {initials}
        </span>
    );
}

/** Logo and name of the firm, for the navy header and footer. */
export function SiteBrand({ logoUrl, large = false }: { logoUrl?: string | null; large?: boolean }) {
    const site = usePublicSite();
    const src = logoUrl ?? (site.demo ? demoLogo : null);
    return (
        <>
            {src ? (
                <img
                    src={src}
                    alt=""
                    className={cx('w-auto object-contain', large ? 'h-14 max-w-[11rem]' : 'h-[3.125rem] max-w-[10rem]')}
                />
            ) : (
                site.initials && (
                    <Initials initials={site.initials} className={large ? 'h-14 text-2xl' : 'h-[3.125rem] text-xl'} />
                )
            )}
            <span
                className={cx(
                    'min-w-0 font-display [overflow-wrap:anywhere]',
                    large ? 'text-[clamp(1.5rem,calc(0.75rem+1.042dvw),2rem)]' : 'text-xl xl:text-2xl',
                )}
            >
                {site.name}
            </span>
        </>
    );
}
