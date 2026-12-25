import { Link } from '@inertiajs/react';

import { buttonClasses, Card } from '../../components/ui';
import { portalStrings } from '../../i18n/portal';
import PortalLayout from '../../layouts/PortalLayout';

interface Props {
    firm: {
        name: string;
        oab_registration: string | null;
    };
    /** Where the firm receives privacy requests, when it has published that. */
    privacy_contact: { email: string | null; phone: string | null };
    privacy_version: string;
}

/** One heading + body block of the privacy notice (legal text: solid, comfortable line length). */
function NoticeSection({ heading, children }: { heading: string; children: string }) {
    return (
        <section className="space-y-1">
            <h2 className="font-serif text-xl leading-tight text-foreground">{heading}</h2>
            <p className="max-w-prose text-sm leading-relaxed text-foreground">{children}</p>
        </section>
    );
}

export default function PortalPrivacy({ firm, privacy_contact, privacy_version }: Props) {
    const t = portalStrings.privacy;
    const controller = `${firm.name}${firm.oab_registration ? ` — ${firm.oab_registration}` : ''}`;
    const contact = [privacy_contact.email, privacy_contact.phone].filter(Boolean).join(' ou ');
    return (
        <PortalLayout title={t.title} firmName={firm.name}>
            <Card as="article" className="space-y-6 p-6">
                <header>
                    <h1 className="font-serif text-3xl leading-tight text-foreground">{t.title}</h1>
                    <p className="mt-2 text-sm text-foreground-muted">{t.subtitle}</p>
                    <p className="mt-1 text-xs text-foreground-muted">Versão {privacy_version}</p>
                </header>
                <NoticeSection heading={t.controllerHeading}>{controller}</NoticeSection>
                <NoticeSection heading={t.purposeHeading}>{t.purposeBody}</NoticeSection>
                <NoticeSection heading={t.securityHeading}>{t.securityBody}</NoticeSection>
                <NoticeSection
                    heading={t.retentionHeading}
                >{`${t.retentionBody} ${t.rightsBody(contact)}`}</NoticeSection>
                <div className="pt-2">
                    <Link href="/portal" className={buttonClasses('secondary')}>
                        {t.backToPortal}
                    </Link>
                </div>
            </Card>
        </PortalLayout>
    );
}
