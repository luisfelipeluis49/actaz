import { Link, usePage } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import { Badge, Button, buttonClasses, Menu } from '@/components/ui';

import { levelLabels, type OpenLevel } from '../../../i18n/case-access';
import { caseTypeLabels, labelFor } from '../../../i18n/cases';
import { unreadableText } from '../../../i18n/unreadable';
import CaseStatusBadge from '../../erp/CaseStatusBadge';
import type { Confidentiality } from '../CaseConfidentialityPanel';
import SealedBadge from '../SealedBadge';
import type { CaseView } from './CaseSummary';
import CopyButton from './CopyButton';
import ErasureRequest from './ErasureRequest';

/** The server offers no deadline for a case in one of these states. */
const ENDED = ['closed', 'archived'];

/** "Novo prazo" with this case already chosen. */
export const newDeadlinePath = (caseId: number) => `/erp/juridico/prazos/novo?processo=${caseId}`;

/** Whether a deadline can be added to this case, by this person. */
export function useCanAddDeadline(status: string): boolean {
    const { court_events } = usePage<{ court_events?: { can_create_deadlines?: boolean } }>().props;
    return court_events?.can_create_deadlines === true && !ENDED.includes(status);
}

function CaseNumber({ number, unreadable = false }: { number: string | null; unreadable?: boolean }) {
    if (unreadable) return <span>{unreadableText.caseNumber}</span>;
    if (!number) return <span>Sem número CNJ</span>;
    return (
        <span className="inline-flex items-center gap-0.5 font-mono text-foreground tabular-nums">
            {number}
            <CopyButton value={number} label="Copiar número do processo" done="Número copiado." />
        </span>
    );
}

/** What tells this case from any other: its state, its number, whose it is. */
export function CaseIdentity({
    legalCase: { status, case_type, case_number, has_unreadable_text },
    sealed,
    level,
    client,
}: {
    legalCase: CaseView;
    sealed: boolean;
    /** Of a case that is not sealed. */
    level?: OpenLevel;
    client: ReactNode;
}) {
    return (
        <div className="flex min-h-7 flex-wrap items-center gap-x-3 gap-y-1">
            <CaseStatusBadge status={status} />
            {sealed && <SealedBadge />}
            {level === 'confidencial' && <Badge tone="info">{levelLabels.confidencial}</Badge>}
            {case_type === 'judicial' ? (
                <CaseNumber number={case_number} unreadable={has_unreadable_text} />
            ) : (
                <span>{labelFor(caseTypeLabels, case_type)}</span>
            )}
            {client}
        </div>
    );
}

function MoreActions({ caseId, retentionUntil }: { caseId: number; retentionUntil: string | null }) {
    const [erasing, setErasing] = useState(false);
    return (
        <>
            <Menu
                label="Mais ações do processo"
                align="start"
                trigger={<Button variant="secondary">Mais</Button>}
                items={[
                    {
                        label: 'Pedido de eliminação de dados (LGPD)…',
                        tone: 'danger',
                        onSelect: () => setErasing(true),
                    },
                ]}
            />
            <ErasureRequest
                caseId={caseId}
                retentionUntil={retentionUntil}
                open={erasing}
                onClose={() => setErasing(false)}
            />
        </>
    );
}

export function CaseActions({
    legalCase: { id, status },
    canManage,
    canGenerate = false,
    confidentiality,
}: {
    legalCase: CaseView;
    canManage: boolean;
    canGenerate?: boolean;
    confidentiality: Confidentiality;
}) {
    const canAddDeadline = useCanAddDeadline(status);
    return (
        <>
            {confidentiality.can_handle_erasure && (
                <MoreActions caseId={id} retentionUntil={confidentiality.retention_until} />
            )}
            {canGenerate && (
                <Link href={`/erp/juridico/modelos?legal_case_id=${id}`} className={buttonClasses('secondary')}>
                    Gerar documento
                </Link>
            )}
            {canManage && (
                <Link href={`/erp/juridico/cases/${id}/editar`} className={buttonClasses('secondary')}>
                    Editar
                </Link>
            )}
            {canAddDeadline && (
                <Link href={newDeadlinePath(id)} className={buttonClasses('primary')}>
                    Novo prazo
                </Link>
            )}
        </>
    );
}
