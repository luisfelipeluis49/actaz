import { Link } from '@inertiajs/react';

import { supervisionText } from '../../i18n/crm';
import { siteIdentityText } from '../../i18n/siteIdentity';
import { SITE_IDENTITY_PATH, type SiteIdentityChecklist } from './nav';

function SiteIdentityAlert({ checklist, currentUrl }: { checklist: SiteIdentityChecklist; currentUrl: string }) {
    return (
        <section
            aria-labelledby="site-intake-status"
            className="mb-4 max-w-2xl rounded-card border border-border bg-warning-subtle p-4 text-sm text-warning-emphasis"
        >
            <h2 id="site-intake-status" className="font-semibold">
                {siteIdentityText.missingTitle}
            </h2>
            <ul className="my-2 list-disc pl-5">
                {checklist.missing.map((field) => (
                    <li key={field}>{siteIdentityText.missing[field]}</li>
                ))}
            </ul>
            {currentUrl !== SITE_IDENTITY_PATH && (
                <Link href={SITE_IDENTITY_PATH} className="ax-focus-ring rounded-control underline">
                    {siteIdentityText.configure}
                </Link>
            )}
        </section>
    );
}

type NoticesProps = {
    siteIdentity: SiteIdentityChecklist | null | undefined;
    supervisorName: string | undefined;
    currentUrl: string;
};

/** Solid (never glass) notices above the page: site-identity checklist and supervision mode. */
export function ShellNotices({ siteIdentity, supervisorName, currentUrl }: NoticesProps) {
    return (
        <>
            {siteIdentity && siteIdentity.website_enabled !== false && siteIdentity.missing.length > 0 && (
                <SiteIdentityAlert checklist={siteIdentity} currentUrl={currentUrl} />
            )}
            {supervisorName && (
                <p
                    data-shell="supervision"
                    className="mb-4 rounded-card border border-border bg-info-subtle p-4 font-medium text-info-emphasis"
                >
                    {supervisionText.notice(supervisorName)}
                </p>
            )}
        </>
    );
}
