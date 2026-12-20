import type { ReactNode } from 'react';

import { formatIsoDateBR, formatTimestampBR } from '../../../i18n/cases';
import { explanationText, sourceKindLabel } from '../../../i18n/caseActExplanations';
import { Badge } from '../../ui';
import { DeliveryBadges, ExplanationStatusBadge, GuardBadge, GuardNotice } from './badges';
import ExplanationReviewForm from './ExplanationReviewForm';
import { type CaseActExplanationView, isEditableExplanation } from './types';

const r = explanationText.readOnly;

function Stamp({ label, value }: { label: string; value: string | null }) {
    if (!value) return null;
    return (
        <p className="text-xs text-foreground-muted">
            {label} <span className="tabular-nums">{formatTimestampBR(value)}</span>
        </p>
    );
}

function ReadOnlyText({ label, children }: { label: string; children: ReactNode }) {
    return (
        <div className="mt-3">
            <p className="text-xs font-medium tracking-wider text-foreground-muted uppercase">{label}</p>
            <p className="mt-1 text-sm leading-relaxed whitespace-pre-wrap text-foreground">{children}</p>
        </div>
    );
}

/** Final states (`sent`, `rejected`), or a viewer without edit rights: text and timestamps only. */
function ReadOnlyBody({ explanation }: { explanation: CaseActExplanationView }) {
    const approved = explanation.approved_text;
    return (
        <>
            <ReadOnlyText label={approved ? r.textLabel : r.draftLabel}>
                {approved ?? explanation.draft_text}
            </ReadOnlyText>
            <div className="mt-2 space-y-0.5">
                <Stamp label={r.approvedAt} value={explanation.approved_at} />
                <Stamp label={r.sentAt} value={explanation.whatsapp_sent_at} />
                <Stamp label={r.rejectedAt} value={explanation.rejected_at} />
            </div>
        </>
    );
}

function ItemHeader({ explanation }: { explanation: CaseActExplanationView }) {
    const date = explanation.act_date ? formatIsoDateBR(explanation.act_date) : explanationText.meta.noDate;
    return (
        <div className="flex flex-wrap items-start justify-between gap-2">
            <div className="min-w-0">
                <h3 className="font-medium text-foreground">{explanation.act_kind_label}</h3>
                <p className="text-xs text-foreground-muted">
                    {sourceKindLabel(explanation.source_kind)} ·{' '}
                    <span className="tabular-nums" data-act-date>
                        {date}
                    </span>
                </p>
            </div>
            <div className="flex flex-wrap gap-1.5">
                <ExplanationStatusBadge explanation={explanation} />
                <GuardBadge explanation={explanation} />
                <DeliveryBadges explanation={explanation} />
                {explanation.model_name && <Badge tone="neutral">{explanation.model_name}</Badge>}
            </div>
        </div>
    );
}

export default function ExplanationItem({
    caseId,
    explanation,
    canManage,
}: {
    caseId: number;
    explanation: CaseActExplanationView;
    canManage: boolean;
}) {
    const editable = canManage && isEditableExplanation(explanation);
    return (
        <li data-explanation-id={explanation.id} className="py-4 first:pt-0 last:pb-0">
            <ItemHeader explanation={explanation} />
            <GuardNotice explanation={explanation} />
            {editable ? (
                <ExplanationReviewForm caseId={caseId} explanation={explanation} />
            ) : (
                <ReadOnlyBody explanation={explanation} />
            )}
        </li>
    );
}
