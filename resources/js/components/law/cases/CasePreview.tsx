import { Link } from '@inertiajs/react';
import { type Ref } from 'react';

import { GlassButton } from '@/components/liquid-glass';

import { caseTypeLabels, clientPoloLabels, formatTimestampBR, labelFor } from '../../../i18n/cases';
import CaseStatusBadge from '../../erp/CaseStatusBadge';
import SealedBadge from '../SealedBadge';
import type { CaseRow } from './CasesTable';

function Fact({ label, value }: { label: string; value: string | null }) {
    return (
        <div>
            <dt className="text-xs text-foreground-muted">{label}</dt>
            <dd className="mt-0.5 text-sm text-foreground">{value ?? '—'}</dd>
        </div>
    );
}

function CloseIcon() {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className="size-4"
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
        >
            <path d="M6 6l12 12M18 6 6 18" strokeLinecap="round" />
        </svg>
    );
}

/** The row's own data only, so a sealed case reveals nothing the list did not show. */
function CaseFacts({ row, areaLabels }: Pick<Props, 'row' | 'areaLabels'>) {
    return (
        <dl className="mt-4 grid grid-cols-2 gap-x-4 gap-y-3">
            <Fact label="Tipo" value={labelFor(caseTypeLabels, row.case_type)} />
            <Fact label="Área" value={row.practice_area ? labelFor(areaLabels, row.practice_area) : null} />
            <Fact label="Juízo" value={row.court} />
            <Fact label="Cliente" value={row.client_name} />
            <Fact label="Polo" value={row.client_polo ? labelFor(clientPoloLabels, row.client_polo) : null} />
            <Fact label="Responsável" value={row.responsible_name} />
            <Fact label="Atualizado em" value={formatTimestampBR(row.updated_at)} />
            {row.subject && <Fact label="Assunto" value={row.subject} />}
        </dl>
    );
}

interface Props {
    row: CaseRow;
    areaLabels: Record<string, string>;
    onClose: () => void;
    headingRef: Ref<HTMLHeadingElement>;
}

/**
 * Peek panel for the selected case. Shows only what the list row already shows, so sealed cases
 * reveal nothing extra. Escape (handled by the parent) or the close button dismisses it.
 */
export default function CasePreview({ row, areaLabels, onClose, headingRef }: Props) {
    return (
        <aside
            aria-labelledby="case-preview-title"
            className="rounded-card border border-border bg-surface p-5 xl:sticky xl:top-4 xl:self-start"
        >
            <div className="flex items-start justify-between gap-3">
                <div className="min-w-0">
                    <p className="text-xs text-foreground-muted">{row.case_number ?? 'Sem número CNJ'}</p>
                    <h2
                        id="case-preview-title"
                        ref={headingRef}
                        tabIndex={-1}
                        className="mt-1 font-serif text-xl text-foreground outline-none"
                    >
                        {row.title}
                    </h2>
                </div>
                <GlassButton aria-label="Fechar resumo" className="w-10 shrink-0 !px-0" onClick={onClose}>
                    <CloseIcon />
                </GlassButton>
            </div>
            <div className="mt-3 flex flex-wrap items-center gap-2">
                <CaseStatusBadge status={row.status} />
                {row.is_sealed && <SealedBadge />}
            </div>
            <CaseFacts row={row} areaLabels={areaLabels} />
            <GlassButton asChild material="tinted" size="lg" className="mt-5 w-full bg-primary text-primary-foreground">
                <Link href={`/erp/juridico/cases/${row.id}`}>Abrir processo</Link>
            </GlassButton>
        </aside>
    );
}
