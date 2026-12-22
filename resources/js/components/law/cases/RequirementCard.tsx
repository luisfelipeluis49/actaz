import { useState } from 'react';

import { Reveal } from '@/components/motion';
import { Badge, type BadgeTone } from '@/components/ui';

import { formatTimestampBR } from '../../../i18n/cases';
import { documentValidationPtBR as t } from '../../../i18n/documentValidation';
import type {
    CaseContactOption,
    CaseVaultOption,
    DocumentRequirementView,
    ExpectedKindOption,
} from '../CaseDocumentRequirements';
import MoreButton from './MoreButton';
import RequirementActions from './RequirementActions';
import { RequirementDialog, type RequirementTask } from './RequirementDialogs';
import { FindingHistory, LatestFinding } from './RequirementFinding';

const statusTones: Record<string, BadgeTone> = {
    pendente: 'neutral',
    recebido: 'info',
    em_validacao: 'info',
    validado: 'success',
    requer_atencao: 'warning',
    recusado: 'danger',
};

export interface RequirementCardProps {
    caseId: number;
    req: DocumentRequirementView;
    canValidate: boolean;
    expectedKinds: ExpectedKindOption[];
    contacts: CaseContactOption[];
    vaultDocuments: CaseVaultOption[];
}

/** What was asked for, of whom, and the file and the decision it already has. */
function RequirementIdentity({ req }: { req: DocumentRequirementView }) {
    const { expected_kind_label, max_age_days, contact_name, vault_document_title } = req;
    const asked = [
        expected_kind_label,
        max_age_days && t.maxAgeLabel(max_age_days),
        contact_name && `${t.holderFieldLabel}: ${contact_name}`,
    ];
    return (
        <div className="min-w-0 flex-1 basis-60">
            <p className="text-sm font-semibold text-foreground">{req.label}</p>
            <p className="mt-0.5 text-xs text-foreground-muted">{asked.filter(Boolean).join(' · ')}</p>
            {vault_document_title && (
                <p className="mt-0.5 text-xs text-foreground-muted">
                    {t.linkedFileLabel}: <span className="font-medium text-foreground">{vault_document_title}</span>
                </p>
            )}
            {req.reviewed_by_name && req.reviewed_at && (
                <p className="mt-0.5 text-xs text-foreground-muted">
                    {t.reviewedBy(req.reviewed_by_name)} em {formatTimestampBR(req.reviewed_at)}
                    {req.review_notes ? `: “${req.review_notes}”` : ''}
                </p>
            )}
        </div>
    );
}

/** The latest automatic check, and the earlier ones for whoever asks. */
function Findings({ req }: { req: DocumentRequirementView }) {
    const [open, setOpen] = useState(false);
    if (!req.latest_result && req.history.length === 0) return null;
    return (
        <div className="mt-3 space-y-2">
            {req.latest_result && <LatestFinding result={req.latest_result} />}
            {open && (
                <Reveal>
                    <FindingHistory history={req.history} />
                </Reveal>
            )}
            {req.history.length > 0 && (
                <MoreButton open={open} onToggle={() => setOpen(!open)}>
                    {`${t.historyTitle} (${req.history.length})`}
                </MoreButton>
            )}
        </div>
    );
}

/** One required document on the dossier (#29): status, AI finding, history and the reviewer's actions. */
export default function RequirementCard({ caseId, req, canValidate, ...options }: RequirementCardProps) {
    const [task, setTask] = useState<RequirementTask | null>(null);
    const base = `/erp/juridico/processos/${caseId}/documentos-exigidos/${req.id}`;
    return (
        <li className="py-3.5">
            <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
                <RequirementIdentity req={req} />
                <div className="flex shrink-0 flex-wrap items-center gap-2">
                    {req.manual_validation && <Badge>{t.manualBadge}</Badge>}
                    <Badge tone={statusTones[req.status] ?? 'neutral'}>
                        {t.statusLabels[req.status] ?? req.status}
                    </Badge>
                    {canValidate && <RequirementActions base={base} req={req} onTask={setTask} />}
                </div>
            </div>
            <Findings req={req} />
            {canValidate && (
                <RequirementDialog task={task} base={base} req={req} onDone={() => setTask(null)} {...options} />
            )}
        </li>
    );
}
