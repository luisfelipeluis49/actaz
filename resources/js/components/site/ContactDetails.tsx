import type { ReactNode } from 'react';

import iconCall from '../../../images/site/icon-call-dark.svg';
import iconLocation from '../../../images/site/icon-location-dark.svg';
import iconMessage from '../../../images/site/icon-message-dark.svg';
import iconTime from '../../../images/site/icon-time-dark.svg';
import type { PublicSite } from './publicSite';
import { Container, cx, type } from './ui';

/**
 * Contact details stay on one line whenever they fit and wrap instead of scrolling when they don't (narrow
 * screens, WCAG 1.4.10; user text spacing, 1.4.12). These helpers keep the suite number and postal code whole and
 * put the e-mail's line breaks after "@" and before the top-level domain.
 */
function keepTogether(text: string) {
    return text.split(/(Conj\. \d+|\d{5}-\d{3})/).map((part, index) =>
        index % 2 ? (
            <span key={index} className="whitespace-nowrap">
                {part}
            </span>
        ) : (
            part
        ),
    );
}

function breakableEmail(email: string) {
    const [local, domain = ''] = email.split('@');
    const dot = domain.includes('.') ? domain.indexOf('.') : domain.length;
    return (
        <>
            {local}@<wbr />
            {domain.slice(0, dot)}
            <wbr />
            {domain.slice(dot)}
        </>
    );
}

const detailText = cx(type.h6, 'min-w-0 text-ink-strong [overflow-wrap:anywhere]');

function Detail({ icon, pad, href, children }: { icon: string; pad: string; href?: string; children: ReactNode }) {
    return (
        <li className="flex min-w-0 items-center justify-center-safe gap-[0.9375rem] lg:justify-start">
            <img src={icon} alt="" className={cx('size-11 shrink-0', pad)} />
            {href ? (
                <a href={href} className={cx(detailText, 'hover:underline hover:underline-offset-4')}>
                    {children}
                </a>
            ) : (
                <span className={detailText}>{children}</span>
            )}
        </li>
    );
}

/** The contact channels that the firm has published. Renders nothing without any. */
export function ContactDetails({ site: { phone, address, email, office_hours: hours } }: { site: PublicSite }) {
    if (!phone && !address && !email && !hours) return null;
    return (
        <Container className="@container mt-12 lg:mt-[9.375dvw]">
            <ul className="grid grid-cols-1 gap-6 @min-[61rem]:grid-cols-[repeat(2,minmax(0,max-content))] @min-[61rem]:justify-between @min-[99.625rem]:grid-cols-[repeat(4,minmax(0,max-content))]">
                {phone && (
                    <Detail icon={iconCall} pad="p-[0.2294rem]" href={`tel:${phone.number}`}>
                        {phone.text}
                    </Detail>
                )}
                {address && (
                    <Detail icon={iconLocation} pad="px-[0.4rem] py-[0.2294rem]">
                        {keepTogether(address)}
                    </Detail>
                )}
                {email && (
                    <Detail icon={iconMessage} pad="px-[0.1719rem] py-[0.2294rem]" href={`mailto:${email}`}>
                        {breakableEmail(email)}
                    </Detail>
                )}
                {hours && (
                    <Detail icon={iconTime} pad="p-[0.2294rem]">
                        {hours}
                    </Detail>
                )}
            </ul>
        </Container>
    );
}

// The Google Maps embed loads for every visitor (owner decision, 2026-12-02; see docs/design/website.md).
export function ContactMap({ address }: { address: string }) {
    const query = encodeURIComponent(address);
    return (
        <div className="mx-auto w-full max-w-[40.25rem] text-center lg:text-left">
            <iframe
                src={`https://maps.google.com/maps?q=${query}&hl=pt-BR&output=embed`}
                title={`Google Maps — ${address}`}
                className="block aspect-[644/950] min-h-[14rem] w-full border-0"
                loading="lazy"
                referrerPolicy="no-referrer"
                allowFullScreen
            />
            <a
                href={`https://www.google.com/maps/dir/?api=1&destination=${query}`}
                target="_blank"
                rel="noreferrer"
                className="mt-4 inline-block underline"
            >
                Como chegar pelo Google Maps
            </a>
        </div>
    );
}
