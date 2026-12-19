import { Head, Link, router, usePage } from '@inertiajs/react';

import {
    APPLIES_TO_LABEL,
    type CalendarEntryRow,
    ENTRY_TYPE_LABEL,
    formatPeriod,
} from '../../../../components/calendar/types';
import { Notice } from '../../../../components/law/tools/Notice';
import { Button, buttonClasses, Card } from '../../../../components/ui';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    suggestions: CalendarEntryRow[];
    can_manage: boolean;
}

const ORIGIN: Record<string, string> = {
    tjsp_json: 'Importado do TJSP',
    seed: 'Dado de referência não confirmado',
};

function reject(suggestion: CalendarEntryRow) {
    const reason = window.prompt(`Rejeitar "${suggestion.title}"? Informe o motivo (opcional):`);
    if (reason !== null) {
        router.post(`/erp/juridico/calendario/sugestoes/${suggestion.id}/rejeicao`, {
            reason: reason.trim() === '' ? null : reason,
        });
    }
}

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

function SuggestionItem({ s, canManage }: { s: CalendarEntryRow; canManage: boolean }) {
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
                    <Button size="sm" variant="secondary" onClick={() => reject(s)}>
                        Rejeitar<span className="sr-only"> {s.title}</span>
                    </Button>
                </div>
            )}
        </Card>
    );
}

export default function CalendarSuggestions({ firm, suggestions, can_manage }: Props) {
    const { status } = usePage<{ status?: string }>().props;
    return (
        <ErpLayout firmName={firm.name} title="Sugestões do calendário forense">
            <Head title="Sugestões do calendário — ActaZ" />
            {typeof status === 'string' && (
                <Notice tone="success" role="status" className="mb-4">
                    {status}
                </Notice>
            )}
            <div className="mb-6 flex flex-wrap items-center gap-4">
                <p className="max-w-3xl text-sm text-foreground-muted">
                    Sugestões nunca entram no cálculo de prazos. Ao aprovar, você confere a fonte, ajusta o alcance e a
                    entrada passa a valer apenas para o seu escritório.
                </p>
                <Link
                    href="/erp/juridico/calendario"
                    className="ax-focus-ring ml-auto rounded-control text-sm font-medium text-info-emphasis hover:underline"
                >
                    Voltar ao calendário
                </Link>
            </div>
            {suggestions.length === 0 ? (
                <div className="rounded-card border border-dashed border-border-strong bg-surface px-6 py-12 text-center text-sm text-foreground-muted">
                    Nenhuma sugestão pendente.
                </div>
            ) : (
                <ul className="space-y-3">
                    {suggestions.map((s) => (
                        <li key={s.id}>
                            <SuggestionItem s={s} canManage={can_manage} />
                        </li>
                    ))}
                </ul>
            )}
        </ErpLayout>
    );
}
