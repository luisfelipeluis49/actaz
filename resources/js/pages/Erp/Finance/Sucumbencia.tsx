import { Head, Link } from '@inertiajs/react';
import { PageTitle } from '../../../components/finance/part-b/Notice';
import {
    EventsTable,
    type FeeEvent,
    SplitRows,
    type SucumbenciaRow,
} from '../../../components/finance/part-b/SucumbenciaTables';
import { buttonClasses, Card, CardTitle } from '../../../components/ui';
import ErpLayout from '../../../layouts/ErpLayout';

type Props = { firm: { name: string }; rows: SucumbenciaRow[]; events: FeeEvent[] };

function EventsSection({ events }: { events: FeeEvent[] }) {
    return (
        <Card as="section" aria-labelledby="fee-events" className="mb-8 p-5">
            <CardTitle as="h2" id="fee-events" className="mb-4">
                Eventos de honorários
            </CardTitle>
            {events.length === 0 ? (
                <p className="text-sm text-foreground-muted">Nenhum evento de honorários registrado.</p>
            ) : (
                <EventsTable events={events} />
            )}
        </Card>
    );
}

function PendingSection({ rows }: { rows: SucumbenciaRow[] }) {
    return (
        <section
            aria-labelledby="pending-splits"
            className="mb-8 rounded-card border border-warning/40 bg-warning-subtle p-5 text-warning-emphasis"
        >
            <h2 id="pending-splits" className="font-serif text-xl">
                Sucumbência pendente de rateio
            </h2>
            {rows.length === 0 ? (
                <p className="mt-2 text-sm">Nenhum valor aguarda rateio.</p>
            ) : (
                <SplitRows title="Valores pendentes de rateio" rows={rows} />
            )}
        </section>
    );
}

function OwedSection({ rows }: { rows: SucumbenciaRow[] }) {
    return (
        <Card as="section" aria-labelledby="lawyer-owed" className="p-5">
            <CardTitle as="h2" id="lawyer-owed" className="mb-4">
                Valores devidos aos advogados
            </CardTitle>
            {rows.length === 0 ? (
                <p className="text-sm text-foreground-muted">Nenhum valor registrado como devido.</p>
            ) : (
                <SplitRows title="Valores devidos a advogados" rows={rows} />
            )}
        </Card>
    );
}

export default function Sucumbencia({ firm, rows, events }: Props) {
    const pending = rows.filter((row) => row.category_code === 'sucumbencia_pendente_rateio');
    const owed = rows.filter((row) => row.category_code === 'sucumbencia_devida_advogado');
    return (
        <ErpLayout firmName={firm.name} title="Honorários de sucumbência">
            <Head title="Honorários de sucumbência — ActaZ" />
            <header className="mb-6 flex flex-wrap items-end justify-between gap-3">
                <div>
                    <p className="text-sm text-foreground-muted">Financeiro</p>
                    <PageTitle>Honorários de sucumbência</PageTitle>
                </div>
                <Link
                    href="/erp/financeiro/honorarios-sucumbencia/rateios"
                    className={buttonClasses('secondary', 'lg')}
                >
                    Acordos e vínculos
                </Link>
            </header>
            <EventsSection events={events} />
            <PendingSection rows={pending} />
            <OwedSection rows={owed} />
        </ErpLayout>
    );
}
