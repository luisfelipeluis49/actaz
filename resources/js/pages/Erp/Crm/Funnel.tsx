import { Head, usePage } from '@inertiajs/react';
import { useState } from 'react';
import { FunnelBoard } from '../../../components/crm/FunnelBoard';
import {
    FunnelFilters,
    LossDialog,
    PendingItemsAlert,
    type PendingItem,
    ProposalSettingsNav,
} from '../../../components/crm/FunnelPanels';
import FunnelStages, { type Stage } from '../../../components/crm/FunnelStages';
import { type FunnelCard, type MovePermissions, useFunnelMove } from '../../../components/crm/useFunnelMove';
import { funnelText as text } from '../../../i18n/crm';
import ErpLayout from '../../../layouts/ErpLayout';

interface OlderOutcomes {
    stage_id: number;
    practice_area: FunnelCard['practice_area'];
    responsible_member_id: number | null;
    count: number;
}

interface Props extends MovePermissions {
    firm: { name: string };
    stages: Stage[];
    opportunities: FunnelCard[];
    older_outcomes: OlderOutcomes[];
    recent_outcome_days: number;
    members: { id: number; name: string }[];
    can_manage_stages: boolean;
    can_manage_conflicts: boolean;
    can_manage_proposal_settings: boolean;
}

type Filterable = { responsible_member_id: number | null; practice_area: string };

function groupByStage(props: Props, member: string, area: string) {
    const matches = (entry: Filterable) => {
        const assigned = entry.responsible_member_id?.toString() ?? 'unassigned';
        return (!member || assigned === member) && (!area || entry.practice_area === area);
    };
    const byStage = new Map<number, FunnelCard[]>();
    for (const card of props.opportunities.filter(matches)) {
        byStage.set(card.stage_id, [...(byStage.get(card.stage_id) ?? []), card]);
    }
    const olderByStage = new Map<number, number>();
    for (const entry of props.older_outcomes.filter(matches)) {
        olderByStage.set(entry.stage_id, (olderByStage.get(entry.stage_id) ?? 0) + entry.count);
    }
    return { byStage, olderByStage };
}

function MoveNotices({ error, status }: { error: string; status: string }) {
    return (
        <>
            {error && (
                <p role="alert" className="text-sm font-medium text-danger">
                    {error}
                </p>
            )}
            <p role="status" className={status ? 'text-sm text-foreground-muted' : 'sr-only'}>
                {status}
            </p>
        </>
    );
}

export default function Funnel(props: Props) {
    const flashItems = usePage().flash.intake_pending_items;
    const pendingItems = Array.isArray(flashItems) ? (flashItems as PendingItem[]) : [];
    const [member, setMember] = useState('');
    const [area, setArea] = useState('');
    const move = useFunnelMove(props);
    const { byStage, olderByStage } = groupByStage(props, member, area);

    return (
        <ErpLayout firmName={props.firm.name} title={text.title}>
            <Head title={text.title} />
            <div className="space-y-5">
                <FunnelFilters
                    members={props.members}
                    member={member}
                    area={area}
                    onMember={setMember}
                    onArea={setArea}
                />
                {props.can_manage_proposal_settings && <ProposalSettingsNav />}
                {props.can_manage_stages && <FunnelStages stages={props.stages} />}
                <MoveNotices error={move.loss ? '' : move.error} status={move.status} />
                <PendingItemsAlert items={pendingItems} />
                <FunnelBoard
                    stages={props.stages}
                    byStage={byStage}
                    olderByStage={olderByStage}
                    recentOutcomeDays={props.recent_outcome_days}
                    move={move}
                    canManageConflicts={props.can_manage_conflicts}
                />
            </div>
            <LossDialog move={move} />
        </ErpLayout>
    );
}
