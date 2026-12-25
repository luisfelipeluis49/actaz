import { Head, Link } from '@inertiajs/react';

import { formatPlainDateBR } from '../../../../components/deadlines/CalculationTrail';
import { CivilInCriminal, type RecountRow } from '../../../../components/deadlines/CivilInCriminal';
import { CivilWithoutArea, type WithoutArea } from '../../../../components/deadlines/CivilWithoutArea';
import { DeadlineList, type DeadlineRow, deadlinesInWords } from '../../../../components/deadlines/DeadlineList';
import { NeedsAssignee, type Waiting } from '../../../../components/deadlines/NeedsAssignee';
import PendingReviews, { type DeadlineReviewRow } from '../../../../components/deadlines/PendingReviews';
import PublicationReviews, { type PublicationReviewRow } from '../../../../components/deadlines/PublicationReviews';
import { FlashStatus } from '../../../../components/deadlines/surface';
import {
    Button,
    buttonClasses,
    EmptyState,
    FilterBar,
    FilterGroup,
    type Filters,
    FilterSelect,
    FilterToggle,
    useFilters,
} from '../../../../components/ui';
import { WORKFLOW_STATUSES, workflowStatusLabels, type WorkflowStatus } from '../../../../i18n/deadlineWorkflow';
import ErpLayout from '../../../../layouts/ErpLayout';

interface CaseOption {
    id: number;
    title: string;
    case_number: string | null;
}

interface Props {
    firm: { id: number; name: string };
    deadlines: DeadlineRow[];
    cases: CaseOption[];
    members: { id: number; name: string }[];
    filters: {
        assignee_id: number | null;
        legal_case_id: number | null;
        workflow_status: WorkflowStatus | null;
        needs_assignee: boolean | null;
    };
    today: string;
    can_manage: boolean;
    needs_assignee: Waiting;
    civil_in_criminal: RecountRow[];
    civil_without_area: WithoutArea;
    reviews: DeadlineReviewRow[];
    publication_reviews: PublicationReviewRow[];
}

const STEPS = WORKFLOW_STATUSES.filter((status) => status !== 'completed').map((status) => ({
    value: status,
    label: workflowStatusLabels[status],
}));

function DeadlineFilters({
    filters,
    cases,
    members,
    today,
}: Pick<Props, 'cases' | 'members' | 'today'> & { filters: Filters }) {
    const people = members.map(({ id, name }) => ({ value: String(id), label: name }));
    const caseOptions = cases.map(({ id, title, case_number }) => ({
        value: String(id),
        label: case_number ? `${case_number} — ${title}` : title,
    }));
    return (
        <FilterBar
            label="Filtrar prazos"
            filters={filters}
            end={<p className="text-sm text-foreground-muted tabular-nums">Hoje: {formatPlainDateBR(today)}</p>}
        >
            <FilterGroup>
                <FilterSelect name="assignee_id" label="Responsável" empty="Todos" options={people} />
                <FilterSelect name="legal_case_id" label="Processo" empty="Todos" options={caseOptions} />
                <FilterSelect name="workflow_status" label="Etapa" empty="Todas" options={STEPS} />
                <FilterToggle name="needs_assignee" label="Precisa de responsável" />
            </FilterGroup>
        </FilterBar>
    );
}

function NewDeadline({ label = 'Novo prazo' }: { label?: string }) {
    return (
        <Link href="/erp/juridico/prazos/novo" className={buttonClasses('primary')}>
            {label}
        </Link>
    );
}

function NoDeadlines({ filters, canManage }: { filters: Filters; canManage: boolean }) {
    if (filters.active) {
        return (
            <EmptyState
                title="Nenhum prazo em aberto com estes filtros."
                action={
                    <Button variant="secondary" onClick={filters.clear}>
                        Limpar filtros
                    </Button>
                }
            />
        );
    }
    return (
        <EmptyState title="Nenhum prazo em aberto." action={canManage && <NewDeadline label="Cadastrar prazo" />}>
            Os prazos dos processos aparecem aqui, do mais próximo ao mais distante.
        </EmptyState>
    );
}

export default function DeadlinesIndex(props: Props) {
    const { firm, deadlines, cases, members, today, can_manage, reviews, publication_reviews } = props;
    const filters = useFilters('/erp/juridico/prazos', props.filters);
    return (
        <ErpLayout
            firmName={firm.name}
            title="Prazos"
            description={<p role="status">{deadlinesInWords(deadlines)}</p>}
            actions={can_manage && <NewDeadline />}
        >
            <Head title="Prazos — ActaZ" />
            <div className="space-y-5">
                <FlashStatus className="" />
                <CivilInCriminal deadlines={props.civil_in_criminal} canCorrect={can_manage} />
                <CivilWithoutArea found={props.civil_without_area} />
                <NeedsAssignee waiting={props.needs_assignee} listed={props.filters.needs_assignee === true} />
                <PendingReviews reviews={reviews} canManage={can_manage} />
                <PublicationReviews reviews={publication_reviews} />
                <DeadlineFilters filters={filters} cases={cases} members={members} today={today} />
                {deadlines.length === 0 ? (
                    <NoDeadlines filters={filters} canManage={can_manage} />
                ) : (
                    <DeadlineList deadlines={deadlines} reviews={publication_reviews} />
                )}
            </div>
        </ErpLayout>
    );
}
