import { Head, usePage } from '@inertiajs/react';
import { Notice, PageTitle } from '../../../components/finance/part-b/Notice';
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
        <ErpLayout firmName={firm.name} title="Rateios de sucumbência">
            <Head title="Rateios de sucumbência — ActaZ" />
            {status && (
                <Notice role="status" tone="success" className="mb-4">
                    {status}
                </Notice>
            )}
            <PageTitle className="mb-6">Acordos de rateio e vínculos</PageTitle>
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
