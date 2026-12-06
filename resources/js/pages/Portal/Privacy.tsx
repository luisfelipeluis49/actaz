import { Link } from '@inertiajs/react';
import { portalStrings } from '../../i18n/portal';
import PortalLayout from '../../layouts/PortalLayout';

interface Props {
    firm: {
        name: string;
        oab_registration: string | null;
        phone: string | null;
    };
    privacy_version: string;
}

export default function PortalPrivacy({ firm, privacy_version }: Props) {
    return (
        <PortalLayout title={portalStrings.privacy.title} firmName={firm.name}>
            <article className="space-y-6 rounded-xl border border-slate-200 bg-white p-6 shadow-sm">
                <header>
                    <h1 className="text-2xl font-semibold text-slate-900">{portalStrings.privacy.title}</h1>
                    <p className="mt-2 text-sm text-slate-600">{portalStrings.privacy.subtitle}</p>
                    <p className="mt-1 text-xs text-slate-500">Versão {privacy_version}</p>
                </header>

                <section className="space-y-1">
                    <h2 className="text-base font-semibold text-slate-900">
                        {portalStrings.privacy.controllerHeading}
                    </h2>
                    <p className="text-sm text-slate-700">
                        {firm.name}
                        {firm.oab_registration ? ` — ${firm.oab_registration}` : ''}
                        {firm.phone ? ` — ${firm.phone}` : ''}
                    </p>
                </section>

                <section className="space-y-1">
                    <h2 className="text-base font-semibold text-slate-900">{portalStrings.privacy.purposeHeading}</h2>
                    <p className="text-sm text-slate-700">{portalStrings.privacy.purposeBody}</p>
                </section>

                <section className="space-y-1">
                    <h2 className="text-base font-semibold text-slate-900">{portalStrings.privacy.securityHeading}</h2>
                    <p className="text-sm text-slate-700">{portalStrings.privacy.securityBody}</p>
                </section>

                <section className="space-y-1">
                    <h2 className="text-base font-semibold text-slate-900">{portalStrings.privacy.retentionHeading}</h2>
                    <p className="text-sm text-slate-700">{portalStrings.privacy.retentionBody}</p>
                </section>

                <div className="pt-2">
                    <Link
                        href="/portal"
                        className="inline-flex rounded-md border border-slate-300 bg-white px-4 py-2 text-sm font-medium text-slate-800 hover:bg-slate-100 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900"
                    >
                        {portalStrings.privacy.backToPortal}
                    </Link>
                </div>
            </article>
        </PortalLayout>
    );
}
