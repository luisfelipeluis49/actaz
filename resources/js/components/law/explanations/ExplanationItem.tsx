import { type ReactNode, useState } from 'react';

import { Unfold } from '@/components/motion';
import { Button, DateBlock } from '@/components/ui';

import { formatIsoDateBR, formatTimestampBR } from '../../../i18n/cases';
import { explanationText, sourceKindLabel } from '../../../i18n/caseActExplanations';
import { DeliveryBadges, ExplanationStatusBadge, GuardBadge, GuardNotice } from './badges';
import ExplanationReviewForm from './ExplanationReviewForm';
import { type CaseActExplanationView, isEditableExplanation } from './types';

const r = explanationText.readOnly;

function Stamp({ label, value }: { label: string; value: string | null }) {
    if (!value) return null;
    return (
        <li>
            {label} <span className="tabular-nums">{formatTimestampBR(value)}</span>
        </li>
    );
}

/** The text as it stands, and what was done with it. */
function ItemText({ explanation }: { explanation: CaseActExplanationView }) {
    const { approved_text, draft_text, model_name } = explanation;
    return (
        <div className="mt-3">
            <h4 className="text-[0.8125rem] text-foreground-muted">{approved_text ? r.textLabel : r.draftLabel}</h4>
            <p className="mt-0.5 max-w-[75ch] text-sm leading-relaxed whitespace-pre-wrap text-foreground">
                {approved_text ?? draft_text}
            </p>
            <ul className="mt-2 flex flex-wrap gap-x-4 gap-y-0.5 text-xs text-foreground-muted empty:hidden">
                <Stamp label={r.approvedAt} value={explanation.approved_at} />
                <Stamp label={r.sentAt} value={explanation.whatsapp_sent_at} />
                <Stamp label={r.rejectedAt} value={explanation.rejected_at} />
                {model_name && <li>{r.writtenBy(model_name)}</li>}
            </ul>
        </div>
    );
}

function ItemHeader({ explanation }: { explanation: CaseActExplanationView }) {
    const { act_date, act_kind_label, source_kind } = explanation;
    return (
        <div className="flex flex-wrap items-center gap-x-3.5 gap-y-2">
            {act_date && (
                <span aria-hidden="true">
                    <DateBlock date={act_date} />
                </span>
            )}
            <div className="min-w-0 flex-1 basis-48">
                <h3 className="text-sm font-semibold text-foreground">{act_kind_label}</h3>
                <p className="mt-0.5 text-xs text-foreground-muted">
                    {sourceKindLabel(source_kind)} ·{' '}
                    <span className="tabular-nums" data-act-date>
                        {act_date ? formatIsoDateBR(act_date) : explanationText.meta.noDate}
                    </span>
                </p>
            </div>
            <div className="flex flex-wrap gap-1.5">
                <GuardBadge explanation={explanation} />
                <DeliveryBadges explanation={explanation} />
                <ExplanationStatusBadge explanation={explanation} />
            </div>
        </div>
    );
}

/** The button that turns into the lawyer's review of the text. */
function Review({ caseId, explanation }: { caseId: number; explanation: CaseActExplanationView }): ReactNode {
    const [open, setOpen] = useState(false);
    const { open: review, change } = explanationText.review;
    return (
        <div className="mt-3">
            <Unfold
                label={explanationText.review.formLabel(explanation.act_kind_label)}
                open={open}
                onOpenChange={setOpen}
                className="rounded-card border border-border bg-surface shadow-elev-1"
                trigger={(props) => (
                    <Button {...props} variant="secondary" size="sm">
                        {explanation.status === 'draft' ? review : change}
                    </Button>
                )}
            >
                {(close) => (
                    <ExplanationReviewForm
                        key={explanation.revision}
                        caseId={caseId}
                        explanation={explanation}
                        onDone={close}
                    />
                )}
            </Unfold>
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
    return (
        <li data-explanation-id={explanation.id} className="py-5 first:pt-0 last:pb-0">
            <ItemHeader explanation={explanation} />
            <GuardNotice explanation={explanation} />
            <ItemText explanation={explanation} />
            {canManage && isEditableExplanation(explanation) && <Review caseId={caseId} explanation={explanation} />}
        </li>
    );
}
