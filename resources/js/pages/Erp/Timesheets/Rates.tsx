import { Head } from '@inertiajs/react';
import { PageTitle } from '../../../components/finance/part-b/Notice';
import {
    type Band,
    BandsSection,
    CasesSection,
    type Member,
    MembersSection,
    type RateCase,
} from '../../../components/timesheets/RateSections';
import ErpLayout from '../../../layouts/ErpLayout';

type Props = { firm: { name: string }; bands: Band[]; members: Member[]; cases: RateCase[] };

export default function Rates({ firm, bands, members, cases }: Props) {
    return (
        <ErpLayout firmName={firm.name} title="Faixas e tarifas" compact>
            <Head title="Faixas e tarifas" />
            <main className="mx-auto w-full max-w-5xl space-y-6 p-4 sm:p-6">
                <header>
                    <PageTitle>Faixas e tarifas</PageTitle>
                    <p className="mt-1 text-sm text-foreground-muted">
                        Tarifas em centavos por hora, disponíveis apenas para administradores.
                    </p>
                </header>
                <BandsSection bands={bands} />
                <MembersSection members={members} bands={bands} />
                <CasesSection cases={cases} />
            </main>
        </ErpLayout>
    );
}
