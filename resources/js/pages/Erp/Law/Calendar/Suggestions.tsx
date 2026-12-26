import { Head, Link } from '@inertiajs/react';
import { useState } from 'react';

import { Lively } from '../../../../components/motion';
import { RejectDialog } from '../../../../components/calendar/RejectDialog';
import {
    APPLIES_TO_LABEL,
    type CalendarEntryRow,
    ENTRY_TYPE_LABEL,
    formatPeriod,
} from '../../../../components/calendar/types';
import { LeadLink } from '../../../../components/deadlines/surface';
import { Button, buttonClasses, Card, EmptyState } from '../../../../components/ui';
import ErpLayout from '../../../../layouts/ErpLayout';
import FlashToast from '../../../../components/FlashToast';

interface Props {
    firm: { id: number; name: string };
    suggestions: CalendarEntryRow[];
    can_manage: boolean;
}

const ORIGIN: Record<string, string> = {
    tjsp_json: 'Importado do TJSP',
    seed: 'Dado de referência não confirmado',
};

function SuggestionSummary({ s }: { s: CalendarEntryRow }) {
    return (
        <div className="min-w-0 flex-1">
            <p className="font-medium text-foreground">{s.title}</p>
            <p className="text-sm text-foreground">
                {formatPeriod(s)} · {ENTRY_TYPE_LABEL[s.entry_type]} · {APPLIES_TO_LABEL[s.applies_to]} ·{' '}
                {s.scope_label}
            </p>
            <p className="mt-1 text-xs text-foreground-muted">
                {ORIGIN[s.import_source ?? ''] ?? 'Sugestão'} — {s.legal_basis}
                {s.source_url && (
                    <>
                        {' '}
                        <a
                            href={s.source_url}
                            target="_blank"
                            rel="noreferrer noopener"
                            className="ax-focus-ring rounded-control text-info-emphasis underline underline-offset-2 hover:text-foreground"
                        >
                            Fonte
                            <span className="sr-only"> (abre em nova aba)</span>
                        </a>
                    </>
                )}
            </p>
        </div>
    );
}

type ItemProps = { s: CalendarEntryRow; canManage: boolean; onReject: (s: CalendarEntryRow) => void };

function SuggestionItem({ s, canManage, onReject }: ItemProps) {
    return (
        <Card as="article" className="flex flex-wrap items-start gap-4 p-4">
            <SuggestionSummary s={s} />
            {canManage && (
                <div className="flex gap-2">
                    <Link
                        href={`/erp/juridico/calendario/sugestoes/${s.id}/aprovacao`}
                        className={buttonClasses('primary', 'sm')}
                    >
                        Conferir e aprovar
                        <span className="sr-only"> {s.title}</span>
                    </Link>
                    <Button size="sm" variant="secondary" onClick={() => onReject(s)}>
                        Rejeitar<span className="sr-only"> {s.title}</span>
                    </Button>
                </div>
            )}
        </Card>
    );
}

export default function CalendarSuggestions({ firm, suggestions, can_manage }: Props) {
    const [rejecting, setRejecting] = useState<CalendarEntryRow | null>(null);
    return (
        <ErpLayout
            firmName={firm.name}
            title="Sugestões do calendário forense"
            lead={<LeadLink href="/erp/juridico/calendario">‹ Voltar ao calendário</LeadLink>}
            description="Sugestões nunca entram no cálculo de prazos. Ao aprovar, você confere a fonte, ajusta o alcance e a entrada passa a valer apenas para o seu escritório."
        >
            <Head title="Sugestões do calendário — ActaZ" />
            <div className="space-y-6">
                <FlashToast />
                {suggestions.length === 0 ? (
                    <EmptyState title="Nenhuma sugestão pendente." />
                ) : (
                    <Lively as="ul" className="space-y-3">
                        {suggestions.map((s) => (
                            <li key={s.id}>
                                <SuggestionItem s={s} canManage={can_manage} onReject={setRejecting} />
                            </li>
                        ))}
                    </Lively>
                )}
            </div>
            {rejecting && <RejectDialog suggestion={rejecting} onClose={() => setRejecting(null)} />}
        </ErpLayout>
    );
}
