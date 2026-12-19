import { Head, Link } from '@inertiajs/react';
import { PageTitle } from '../../../components/finance/part-b/Notice';
import { EntriesTable } from '../../../components/timesheets/EntriesTable';
import { type CaseOption, NewEntryForm, ReportPicker, type TimeEntry } from '../../../components/timesheets/EntryForms';
import ErpLayout from '../../../layouts/ErpLayout';

type Props = { firm: { name: string }; cases: CaseOption[]; entries: TimeEntry[]; is_admin: boolean };

const linkClass = 'ax-focus-ring rounded-control text-primary underline';

function HeaderLinks({ cases, isAdmin }: { cases: CaseOption[]; isAdmin: boolean }) {
    return (
        <div className="flex flex-wrap gap-3 text-sm">
            <Link className={linkClass} href="/erp/horas/aprovacoes">
                Fila de aprovação
            </Link>
            {isAdmin && (
                <>
                    <Link className={linkClass} href="/erp/horas/tarifas">
                        Faixas e tarifas
                    </Link>
                    {cases[0] && (
                        <Link className={linkClass} href={`/erp/horas/processos/${cases[0].id}/configuracao`}>
                            Cobrança do processo
                        </Link>
                    )}
                </>
            )}
        </div>
    );
}

export default function Index({ firm, cases, entries, is_admin }: Props) {
    return (
        <ErpLayout firmName={firm.name} title="Horas" compact>
            <Head title="Horas" />
            <main className="mx-auto w-full max-w-6xl space-y-6 p-4 sm:p-6">
                <header className="flex flex-wrap items-center justify-between gap-3">
                    <div>
                        <PageTitle>Horas</PageTitle>
                        <p className="mt-1 text-sm text-foreground-muted">Sua semana de atividades</p>
                    </div>
                    <HeaderLinks cases={cases} isAdmin={is_admin} />
                </header>
                {is_admin && cases.length > 0 && <ReportPicker cases={cases} />}
                <NewEntryForm cases={cases} />
                <EntriesTable entries={entries} isAdmin={is_admin} />
            </main>
        </ErpLayout>
    );
}
