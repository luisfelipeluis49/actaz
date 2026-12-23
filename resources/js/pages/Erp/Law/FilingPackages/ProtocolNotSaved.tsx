import { Head, Link } from '@inertiajs/react';

import { AuthCard } from '../../../../components/erp/StandaloneShell';
import { buttonClasses } from '../../../../components/ui';
import { FILING_BASE, protocolNotSavedText as t } from '../../../../i18n/filingPackages';

interface Props {
    package_id: number;
    protocol_number: string;
}

/** The only place that shows a protocol number the database refused, so it stays free of the usual layout. */
export default function ProtocolNotSaved({ package_id, protocol_number }: Props) {
    return (
        <>
            <Head title={t.title} />
            <AuthCard title={t.title} subtitle={t.lead}>
                <div role="alert" className="mt-6">
                    <p className="text-sm text-foreground-muted">{t.numberLabel}</p>
                    <p className="mt-1 text-xl font-semibold break-all text-foreground tabular-nums select-all">
                        {protocol_number}
                    </p>
                </div>
                <p className="mt-6 text-sm text-foreground">{t.next}</p>
                <Link href={`${FILING_BASE}/${package_id}`} className={buttonClasses('primary', 'md', 'mt-6')}>
                    {t.open}
                </Link>
            </AuthCard>
        </>
    );
}
