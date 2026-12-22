import { Head, Link } from '@inertiajs/react';
import { useState } from 'react';

import { EntriesTable } from '../../../../components/calendar/EntriesTable';
import { RevokeDialog } from '../../../../components/calendar/RevokeDialog';
import type { CalendarEntryRow, CourtOption } from '../../../../components/calendar/types';
import { FlashStatus } from '../../../../components/deadlines/surface';
import { buttonClasses, EmptyState, FilterBar, FilterGroup, FilterSelect, useFilters } from '../../../../components/ui';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    entries: CalendarEntryRow[];
    courts: CourtOption[];
    filters: { court_id: number | null; year: number | null };
    pending_suggestions: number;
    can_manage: boolean;
}

type FilterProps = { courts: CourtOption[]; filters: Props['filters']; year: number };

/** The year the server assumes when none is asked for. */
const currentYear = () =>
    new Intl.DateTimeFormat('en-CA', { timeZone: 'America/Sao_Paulo', year: 'numeric' }).format(new Date());

function CalendarFilters({ courts, filters, year }: FilterProps) {
    const state = useFilters(
        '/erp/juridico/calendario',
        { court_id: filters.court_id, year },
        { defaults: { year: currentYear() } },
    );
    const tribunals = courts.filter((c) => c.court_unit_id === null);
    const years = [year - 1, year, year + 1, year + 2];
    return (
        <FilterBar label="Filtrar calendário" filters={state}>
            <FilterGroup>
                <FilterSelect
                    name="court_id"
                    label="Tribunal"
                    empty="Todos"
                    options={tribunals.map((c) => ({ value: String(c.court_id), label: c.label }))}
                />
                <FilterSelect
                    name="year"
                    label="Ano"
                    options={years.map((y) => ({ value: String(y), label: String(y) }))}
                />
            </FilterGroup>
        </FilterBar>
    );
}

function Intro() {
    return (
        <p className="max-w-3xl text-sm text-foreground-muted">
            Feriados nacionais (Leis 662/1949, 6.802/1980 e 14.759/2023), os feriados da Justiça Federal (Lei
            5.010/1966, Art. 62) e a suspensão de 20/12 a 20/01 (Art. 220 CPC) são aplicados automaticamente. Aqui ficam
            os feriados, suspensões e indisponibilidades de cada tribunal, sempre com o ato e a fonte. Dados de
            referência do ActaZ são somente leitura; as entradas do escritório valem só para o escritório.
        </p>
    );
}

function HeaderActions({ pending, canManage }: { pending: number; canManage: boolean }) {
    return (
        <>
            <Link href="/erp/juridico/calendario/sugestoes" className={buttonClasses('secondary')}>
                Sugestões pendentes ({pending})
            </Link>
            {canManage && (
                <Link href="/erp/juridico/calendario/novo" className={buttonClasses('primary')}>
                    Nova entrada
                </Link>
            )}
        </>
    );
}

export default function CalendarIndex({ firm, entries, courts, filters, pending_suggestions, can_manage }: Props) {
    const [revoking, setRevoking] = useState<CalendarEntryRow | null>(null);
    const year = filters.year ?? Number(currentYear());
    return (
        <ErpLayout
            firmName={firm.name}
            title="Calendário forense"
            actions={<HeaderActions pending={pending_suggestions} canManage={can_manage} />}
        >
            <Head title="Calendário forense — ActaZ" />
            <div className="space-y-6">
                <FlashStatus className="" />
                <Intro />
                <CalendarFilters courts={courts} filters={filters} year={year} />
                {entries.length === 0 ? (
                    <EmptyState title="Nenhuma entrada para o filtro selecionado." />
                ) : (
                    <EntriesTable entries={entries} year={year} canManage={can_manage} onRevoke={setRevoking} />
                )}
            </div>
            <RevokeDialog entry={revoking} onClose={() => setRevoking(null)} />
        </ErpLayout>
    );
}
