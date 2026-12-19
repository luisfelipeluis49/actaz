import { Head, Link, router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import { EntriesTable } from '../../../../components/calendar/EntriesTable';
import { RevokeDialog } from '../../../../components/calendar/RevokeDialog';
import type { CalendarEntryRow, CourtOption } from '../../../../components/calendar/types';
import { Notice } from '../../../../components/law/tools/Notice';
import { buttonClasses, FormField, Select } from '../../../../components/ui';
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

function applyFilter(
    current: { court_id: number | null; year: number },
    next: { court_id?: number | null; year?: number },
) {
    const query = { ...current, ...next };
    router.get(
        '/erp/juridico/calendario',
        Object.fromEntries(Object.entries(query).filter(([, v]) => v !== null && v !== undefined)) as Record<
            string,
            number
        >,
        { preserveState: true, replace: true },
    );
}

function CalendarFilters({ courts, filters, year }: FilterProps) {
    const tribunals = courts.filter((c) => c.court_unit_id === null);
    const current = { court_id: filters.court_id, year };
    const years = [year - 1, year, year + 1, year + 2].filter((y, i, all) => all.indexOf(y) === i);
    return (
        <>
            <FormField id="filter-court" label="Tribunal">
                <Select
                    value={filters.court_id ?? ''}
                    onChange={(e) =>
                        applyFilter(current, { court_id: e.target.value === '' ? null : Number(e.target.value) })
                    }
                    placeholder="Todos"
                    options={tribunals.map((c) => ({ value: String(c.court_id), label: c.label }))}
                />
            </FormField>
            <FormField id="filter-year" label="Ano">
                <Select
                    value={year}
                    onChange={(e) => applyFilter(current, { year: Number(e.target.value) })}
                    options={years.map((y) => ({ value: String(y), label: String(y) }))}
                />
            </FormField>
        </>
    );
}

function Intro() {
    return (
        <p className="mb-6 max-w-3xl text-sm text-foreground-muted">
            Feriados nacionais (Leis 662/1949, 6.802/1980 e 14.759/2023), os feriados da Justiça Federal (Lei
            5.010/1966, Art. 62) e a suspensão de 20/12 a 20/01 (Art. 220 CPC) são aplicados automaticamente. Aqui ficam
            os feriados, suspensões e indisponibilidades de cada tribunal, sempre com o ato e a fonte. Dados de
            referência do ActaZ são somente leitura; as entradas do escritório valem só para o escritório.
        </p>
    );
}

function Toolbar(props: FilterProps & { pending: number; canManage: boolean }) {
    return (
        <div className="mb-6 flex flex-wrap items-end gap-4">
            <CalendarFilters courts={props.courts} filters={props.filters} year={props.year} />
            <Link
                href="/erp/juridico/calendario/sugestoes"
                className="ax-focus-ring rounded-control text-sm font-medium text-info-emphasis hover:underline"
            >
                Sugestões pendentes ({props.pending})
            </Link>
            {props.canManage && (
                <Link href="/erp/juridico/calendario/novo" className={buttonClasses('primary', 'md', 'ml-auto')}>
                    Nova entrada
                </Link>
            )}
        </div>
    );
}

export default function CalendarIndex({ firm, entries, courts, filters, pending_suggestions, can_manage }: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const [revoking, setRevoking] = useState<CalendarEntryRow | null>(null);
    const year = filters.year ?? new Date().getFullYear();
    return (
        <ErpLayout firmName={firm.name} title="Calendário forense">
            <Head title="Calendário forense — ActaZ" />
            {typeof status === 'string' && (
                <Notice tone="success" role="status" className="mb-4">
                    {status}
                </Notice>
            )}
            <Intro />
            <Toolbar
                courts={courts}
                filters={filters}
                year={year}
                pending={pending_suggestions}
                canManage={can_manage}
            />
            {entries.length === 0 ? (
                <div className="rounded-card border border-dashed border-border-strong bg-surface px-6 py-12 text-center text-sm text-foreground-muted">
                    Nenhuma entrada para o filtro selecionado.
                </div>
            ) : (
                <EntriesTable entries={entries} year={year} canManage={can_manage} onRevoke={setRevoking} />
            )}
            <RevokeDialog entry={revoking} onClose={() => setRevoking(null)} />
        </ErpLayout>
    );
}
