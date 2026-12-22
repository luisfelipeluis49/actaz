import { Head, Link, usePage } from '@inertiajs/react';
import { Notice } from '../../../components/finance/part-b/Notice';
import {
    type Agreement,
    AgreementForm,
    AgreementsTable,
    MembersSection,
    type SplitMember,
} from '../../../components/finance/part-b/SplitAgreements';
import { Card, CardTitle } from '../../../components/ui';
import ErpLayout from '../../../layouts/ErpLayout';

type Props = { firm: { name: string }; members: SplitMember[]; agreements: Agreement[] };

export default function SucumbenciaSplits({ firm, members, agreements }: Props) {
    const { status } = usePage<{ status?: string }>().props;
    return (
        <ErpLayout
            firmName={firm.name}
            title="Acordos de rateio e vínculos"
            lead={
                <Link
                    className="ax-focus-ring rounded-control underline underline-offset-4"
                    href="/erp/financeiro/honorarios-sucumbencia"
                >
                    ← Honorários de sucumbência
                </Link>
            }
        >
            <Head title="Rateios de sucumbência — ActaZ" />
            {status && (
                <Notice role="status" tone="success" className="mb-4">
                    {status}
                </Notice>
            )}
            <MembersSection members={members} />
            <Card as="section" aria-labelledby="agreements" className="p-5">
                <CardTitle as="h2" id="agreements" className="mb-4">
                    Acordos assinados
                </CardTitle>
                <AgreementsTable agreements={agreements} />
                <AgreementForm members={members} />
            </Card>
        </ErpLayout>
    );
}
