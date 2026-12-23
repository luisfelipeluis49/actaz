import { Head, Link } from '@inertiajs/react';

import { buttonClasses, Card } from '../../../../components/ui';
import { FILING_BASE, protocolNotSavedText as t } from '../../../../i18n/filingPackages';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    package_id: number;
    protocol_number: string;
}

/** The only place that shows a protocol number the database refused. */
export default function ProtocolNotSaved({ package_id, protocol_number }: Props) {
    return (
        <ErpLayout title={t.title} description={t.lead}>
            <Head title={t.title} />
            <Card className="mt-6 max-w-2xl p-6">
                <div role="alert">
                    <p className="text-sm text-foreground-muted">{t.numberLabel}</p>
                    <p className="mt-1 text-xl font-semibold break-all text-foreground tabular-nums select-all">
                        {protocol_number}
                    </p>
                </div>
                <p className="mt-6 text-sm text-foreground">{t.next}</p>
                <Link href={`${FILING_BASE}/${package_id}`} className={buttonClasses('primary', 'md', 'mt-6')}>
                    {t.open}
                </Link>
            </Card>
        </ErpLayout>
    );
}
