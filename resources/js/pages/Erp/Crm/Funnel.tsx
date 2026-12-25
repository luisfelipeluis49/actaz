import { Head, usePage } from '@inertiajs/react';
import { useState } from 'react';

import { FunnelBoard } from '../../../components/crm/funnel/FunnelBoard';
import {
    BOARD_FILTERS,
    countOlder,
    filterCards,
    FunnelFilterBar,
    peopleOnBoard,
} from '../../../components/crm/funnel/FunnelFilters';
import { FunnelNotices, type PendingItem } from '../../../components/crm/funnel/FunnelNotices';
import { LossDialog } from '../../../components/crm/funnel/LossDialog';
import { OpportunityDialog } from '../../../components/crm/funnel/OpportunityDialog';
import { StagesDialog } from '../../../components/crm/funnel/StagesDialog';
import type { FunnelCard, MovePermissions, OlderOutcomes, Stage } from '../../../components/crm/funnel/types';
import { type FunnelMove, useFunnelMove } from '../../../components/crm/funnel/useFunnelMove';
import { useLocalFilters } from '../../../components/crm/useLocalFilters';
import { Button, Menu } from '../../../components/ui';
import { funnelText as text } from '../../../i18n/crm';
import { minimumText, templateText } from '../../../i18n/proposals';
import ErpLayout from '../../../layouts/ErpLayout';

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

function summaryOf(cards: FunnelCard[], stages: Stage[]): string {
    const open = new Set(stages.filter((stage) => stage.kind === 'open').map((stage) => stage.id));
    const active = cards.filter((card) => open.has(card.stage_id));
    const due = active.filter((card) => card.follow_up_due).length;
    const pending = active.filter((card) => card.required_checklist_pending_count > 0).length;
    return text.summary(active.length, due, pending);
}

function MoreMenu({ props, onStages }: { props: Props; onStages: () => void }) {
    const settings = props.can_manage_proposal_settings;
    return (
        <Menu
            label={text.moreLabel}
            trigger={<Button variant="secondary">{text.more}</Button>}
            items={[
                props.can_manage_stages && { label: text.stageSettings, onSelect: onStages },
                settings && { label: templateText.title, href: '/erp/crm/propostas/modelos', separated: true },
                settings && { label: minimumText.title, href: '/erp/crm/propostas/tabela-seccional' },
            ]}
        />
    );
}

/** The board and everything that opens over it. */
function FunnelScreen({ props, move }: { props: Props; move: FunnelMove }) {
    const { stages } = props;
    const flashItems = usePage().flash.intake_pending_items;
    const pendingItems = Array.isArray(flashItems) ? (flashItems as PendingItem[]) : [];
    const [opened, setOpened] = useState<number | null>(null);
    const filters = useLocalFilters(BOARD_FILTERS);
    const cards = filterCards(move.cards, filters.values);
    const card = move.cards.find(({ id }) => id === opened) ?? null;
    return (
        <>
            <div className="flex flex-col gap-4">
                <FunnelFilterBar
                    filters={filters}
                    members={peopleOnBoard(props.members, move.cards)}
                    found={cards.length}
                />
                <FunnelNotices error={move.loss ? '' : move.error} status={move.status} items={pendingItems} />
                <FunnelBoard
                    stages={stages}
                    cards={cards}
                    older={countOlder(props.older_outcomes, filters.values)}
                    recentOutcomeDays={props.recent_outcome_days}
                    move={move}
                    openedCard={opened}
                    onOpen={setOpened}
                />
            </div>
            <OpportunityDialog
                card={card}
                stage={stages.find((stage) => stage.id === card?.stage_id)}
                conflict={move.conflict}
                canManageConflicts={props.can_manage_conflicts}
                onChecked={move.forgetConflict}
                onClose={() => setOpened(null)}
            />
            <LossDialog move={move} />
        </>
    );
}

export default function Funnel(props: Props) {
    const { stages } = props;
    const [settings, setSettings] = useState(false);
    const move = useFunnelMove(props.opportunities, stages, props);
    return (
        <ErpLayout
            firmName={props.firm.name}
            title={text.title}
            description={<p>{summaryOf(move.cards, stages)}</p>}
            actions={<MoreMenu props={props} onStages={() => setSettings(true)} />}
        >
            <Head title={text.title} />
            <FunnelScreen props={props} move={move} />
            <StagesDialog open={settings} onClose={() => setSettings(false)} stages={stages} />
        </ErpLayout>
    );
}
