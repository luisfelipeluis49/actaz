import { useState } from 'react';

import { Badge, Button } from '@/components/ui';

import { formatPlainDate } from '../agenda/dates';
import {
    hearingModeLabels,
    hearingStatusLabels,
    hearingStrings as t,
    hearingTypeLabels,
    labelOf,
} from '../../i18n/hearings';
import HearingDeadlineDialog from './HearingDeadlineDialog';
import HearingDialog from './HearingDialog';
import SectionCard from './section-card';
import type { HearingRule, HearingView, MemberOption } from './types';

interface Props {
    caseId: number;
    hearings: HearingView[];
    members: MemberOption[];
    canManage: boolean;
    /** Deadlines counted back from a hearing (#103). Empty or absent: no button. */
    hearingRules?: HearingRule[];
    canCreateDeadlines?: boolean;
}

function HearingDetails({ hearing }: { hearing: HearingView }) {
    return (
        <div className="flex flex-col gap-0.5">
            <span className="font-medium text-foreground">{labelOf(hearingTypeLabels, hearing.hearing_type)}</span>
            <span className="text-foreground tabular-nums">
                {formatPlainDate(hearing.date)} · {hearing.start_time}
                {hearing.end_time ? `–${hearing.end_time}` : ''} · {labelOf(hearingModeLabels, hearing.mode)}
            </span>
            {hearing.location && <span className="break-words text-foreground-muted">{hearing.location}</span>}
            {hearing.link && (
                <a
                    href={hearing.link}
                    target="_blank"
                    rel="noreferrer noopener"
                    className="ax-focus-ring rounded-control break-all text-primary underline"
                >
                    {hearing.link}
                </a>
            )}
            {hearing.responsible_name && <span className="text-foreground-muted">{hearing.responsible_name}</span>}
            {hearing.outcome_notes && (
                <span className="whitespace-pre-line text-foreground-muted">{hearing.outcome_notes}</span>
            )}
        </div>
    );
}

interface RowProps {
    hearing: HearingView;
    canManage: boolean;
    /** Offers the backward-deadline button (permission, not cancelled, a rule exists). */
    canDerive: boolean;
    onDeadline: () => void;
    onEdit: () => void;
}

function HearingRow({ hearing, canManage, canDerive, onDeadline, onEdit }: RowProps) {
    const date = formatPlainDate(hearing.date);
    return (
        <li className="flex flex-wrap items-start justify-between gap-2 py-3 text-sm">
            <HearingDetails hearing={hearing} />
            <div className="flex items-center gap-2">
                <Badge>{labelOf(hearingStatusLabels, hearing.status)}</Badge>
                {canDerive && (
                    <Button
                        variant="secondary"
                        size="sm"
                        aria-label={t.backward.buttonLabel(date)}
                        onClick={onDeadline}
                    >
                        {t.backward.button}
                    </Button>
                )}
                {canManage && (
                    <Button variant="secondary" size="sm" aria-label={`Editar audiência de ${date}`} onClick={onEdit}>
                        Editar
                    </Button>
                )}
            </div>
        </li>
    );
}

interface DialogsProps {
    caseId: number;
    members: MemberOption[];
    editing: HearingView | 'new' | null;
    deadlineFor: HearingView | null;
    rulesFor: (hearing: HearingView) => HearingRule[];
    closeEditing: () => void;
    closeDeadline: () => void;
}

function HearingDialogs({ caseId, members, editing, deadlineFor, rulesFor, ...close }: DialogsProps) {
    return (
        <>
            {deadlineFor !== null && (
                <HearingDeadlineDialog
                    hearing={deadlineFor}
                    rules={rulesFor(deadlineFor)}
                    members={members}
                    onClose={close.closeDeadline}
                />
            )}
            {editing !== null && (
                <HearingDialog
                    hearing={editing === 'new' ? null : editing}
                    caseId={caseId}
                    members={members}
                    onClose={close.closeEditing}
                />
            )}
        </>
    );
}

/** "Audiências" section of the case dossier (#30). */
export default function HearingsSection(props: Props) {
    const { caseId, hearings, members, canManage, hearingRules = [], canCreateDeadlines = false } = props;
    const [editing, setEditing] = useState<HearingView | 'new' | null>(null);
    const [deadlineFor, setDeadlineFor] = useState<HearingView | null>(null);
    const rulesFor = (hearing: HearingView) => hearingRules.filter((r) => r.hearing_type === hearing.hearing_type);
    const canDerive = (hearing: HearingView) =>
        canManage && canCreateDeadlines && hearing.status !== 'cancelled' && rulesFor(hearing).length > 0;
    const dialogState = { caseId, members, editing, deadlineFor, rulesFor };

    return (
        <SectionCard
            headingId="case-hearings"
            title={t.hearings}
            newLabel={canManage ? t.newHearing : undefined}
            onNew={() => setEditing('new')}
            empty={t.noHearings}
            isEmpty={hearings.length === 0}
            dialogs={
                <HearingDialogs
                    {...dialogState}
                    closeEditing={() => setEditing(null)}
                    closeDeadline={() => setDeadlineFor(null)}
                />
            }
        >
            {hearings.map((hearing) => (
                <HearingRow
                    key={hearing.id}
                    hearing={hearing}
                    canManage={canManage}
                    canDerive={canDerive(hearing)}
                    onDeadline={() => setDeadlineFor(hearing)}
                    onEdit={() => setEditing(hearing)}
                />
            ))}
        </SectionCard>
    );
}
