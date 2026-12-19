import { Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { PortalAuthCard } from '../../components/portal/PortalAuthCard';
import { Button, buttonClasses } from '../../components/ui';
import { portalStrings } from '../../i18n/portal';
import PortalLayout from '../../layouts/PortalLayout';

interface Firm {
    name: string;
    slug: string;
    oab_registration: string | null;
    phone: string | null;
    whatsapp_number: string | null;
}

interface Props {
    firm: Firm;
    token: string;
    has_token: boolean;
}

const t = portalStrings.magic;
const ERROR_ID = 'portal-magic-error';
const linkClass =
    'ax-focus-ring rounded-control font-medium text-foreground underline underline-offset-2 hover:no-underline';

function FirmHelp({ firm }: { firm: Firm }) {
    if (!firm.phone && !firm.whatsapp_number) {
        return null;
    }
    return (
        <p className="mt-4 text-sm text-foreground-muted">
            {t.helpPrefix}{' '}
            {firm.phone && (
                <span className="whitespace-nowrap">
                    {t.phoneLabel} {firm.phone}
                </span>
            )}
            {firm.phone && firm.whatsapp_number && ' · '}
            {firm.whatsapp_number && (
                <span className="whitespace-nowrap">
                    {t.whatsappLabel} {firm.whatsapp_number}
                </span>
            )}
        </p>
    );
}

/** Explicit confirmation: the link is consumed only by this POST, never by the GET a mail scanner makes. */
function ConfirmForm({ token }: { token: string }) {
    const form = useForm({ token });
    const error = form.errors.token;
    const submit = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        form.post('/portal/magic');
    };
    return (
        <form onSubmit={submit} className="mt-6 space-y-4" noValidate>
            {error && (
                <p
                    id={ERROR_ID}
                    role="alert"
                    className="rounded-control border border-danger bg-danger-subtle px-3 py-2 text-sm font-medium text-danger-emphasis"
                >
                    {error}
                </p>
            )}
            <Button
                type="submit"
                size="lg"
                className="w-full"
                loading={form.processing}
                loadingLabel={t.submitting}
                aria-describedby={error ? ERROR_ID : undefined}
            >
                {t.submit}
            </Button>
            <p className="text-sm text-foreground-muted">{t.scannerNote}</p>
        </form>
    );
}

function ConfirmCard({ firm, token }: { firm: Firm; token: string }) {
    return (
        <PortalAuthCard
            title={t.title}
            subtitle={t.subtitle(firm.name)}
            footerHref="/portal/entrar"
            footerLabel={t.requestNewLink}
        >
            <ConfirmForm token={token} />
            <nav aria-label={t.alternativesLabel} className="mt-4 text-center text-sm">
                <Link href="/portal/codigo" className={linkClass}>
                    {t.useCode}
                </Link>
            </nav>
            <FirmHelp firm={firm} />
        </PortalAuthCard>
    );
}

function MissingTokenCard({ firm }: { firm: Firm }) {
    return (
        <PortalAuthCard
            title={t.missingTitle}
            subtitle={t.missingSubtitle(firm.name)}
            footerHref="/portal/codigo"
            footerLabel={t.haveCode}
        >
            <div
                role="status"
                data-magic="missing"
                className="mt-6 rounded-control border border-warning bg-warning-subtle px-3 py-2 text-sm text-warning-emphasis"
            >
                {t.missingBody}
            </div>
            <Link href="/portal/entrar" className={buttonClasses('primary', 'lg', 'mt-4 w-full')}>
                {t.requestNewAccess}
            </Link>
            <FirmHelp firm={firm} />
        </PortalAuthCard>
    );
}

export default function PortalMagicConfirm({ firm, token, has_token }: Props) {
    return (
        <PortalLayout title={has_token ? t.title : t.missingTitle} firmName={firm.name}>
            {has_token ? <ConfirmCard firm={firm} token={token} /> : <MissingTokenCard firm={firm} />}
        </PortalLayout>
    );
}
