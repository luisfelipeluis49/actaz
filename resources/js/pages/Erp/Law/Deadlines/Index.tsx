import { Head, Link, router } from '@inertiajs/react';

import { formatPlainDateBR } from '../../../../components/deadlines/CalculationTrail';
import { type DeadlineRow, DeadlinesTable } from '../../../../components/deadlines/DeadlinesTable';
import PendingReviews, { type DeadlineReviewRow } from '../../../../components/deadlines/PendingReviews';
import PublicationReviews, { type PublicationReviewRow } from '../../../../components/deadlines/PublicationReviews';
import { EmptyState, FlashStatus } from '../../../../components/deadlines/surface';
import { buttonClasses, FormField, Select } from '../../../../components/ui';
import { WORKFLOW_STATUSES, workflowStatusLabels, type WorkflowStatus } from '../../../../i18n/deadlineWorkflow';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Option {
    id: number;
    title?: string;
    name?: string;
    case_number?: string | null;
}

type Filters = {
    assignee_id: number | null;
    legal_case_id: number | null;
    workflow_status: WorkflowStatus | null;
};

interface Props {
    firm: { id: number; name: string };
    deadlines: DeadlineRow[];
    cases: Option[];
    members: Option[];
    filters: Filters;
    today: string;
    can_manage: boolean;
    reviews: DeadlineReviewRow[];
    publication_reviews: PublicationReviewRow[];
}

function applyFilter(filters: Filters, key: keyof Filters, value: string) {
    const parsed = value === '' ? null : key === 'workflow_status' ? value : Number(value);
    const next = { ...filters, [key]: parsed };
    const query = Object.fromEntries(Object.entries(next).filter(([, v]) => v !== null)) as Record<
        string,
        number | string
    >;
    router.get('/erp/juridico/prazos', query, {
        preserveState: true,
        replace: true,
    });
}

const WORKFLOW_OPTIONS = WORKFLOW_STATUSES.filter((s) => s !== 'completed').map((s) => ({
    value: s,
    label: workflowStatusLabels[s],
}));

function FilterBar({ cases, members, filters, today, can_manage }: Props) {
    const onChange = (key: keyof Filters) => (e: { target: { value: string } }) =>
        applyFilter(filters, key, e.target.value);
    return (
        <div className="mb-6 flex flex-wrap items-end gap-4">
            <FormField id="filter-assignee" label="Responsável">
                <Select value={filters.assignee_id ?? ''} onChange={onChange('assignee_id')} placeholder="Todos">
                    {members.map((m) => (
                        <option key={m.id} value={m.id}>
                            {m.name}
                        </option>
                    ))}
                </Select>
            </FormField>
            <FormField id="filter-case" label="Processo" className="max-w-xs">
                <Select value={filters.legal_case_id ?? ''} onChange={onChange('legal_case_id')} placeholder="Todos">
                    {cases.map((c) => (
                        <option key={c.id} value={c.id}>
                            {c.case_number ? `${c.case_number} — ${c.title}` : c.title}
                        </option>
                    ))}
                </Select>
            </FormField>
            <FormField id="filter-workflow" label="Etapa">
                <Select
                    value={filters.workflow_status ?? ''}
                    onChange={onChange('workflow_status')}
                    placeholder="Todas"
                    options={WORKFLOW_OPTIONS}
                />
            </FormField>
            <p className="pb-2 text-sm text-foreground-muted">Hoje: {formatPlainDateBR(today)}</p>
            {can_manage && (
                <Link href="/erp/juridico/prazos/novo" className={buttonClasses('primary', 'md', 'ml-auto')}>
                    Novo prazo
                </Link>
            )}
        </div>
    );
}

export default function DeadlinesIndex(props: Props) {
    const { firm, deadlines, can_manage, reviews, publication_reviews } = props;
    return (
        <ErpLayout firmName={firm.name} title="Prazos">
            <Head title="Prazos — ActaZ" />
            <FlashStatus />

            <PendingReviews reviews={reviews} canManage={can_manage} />
            <PublicationReviews reviews={publication_reviews} />
            <FilterBar {...props} />

            {deadlines.length === 0 ? (
                <EmptyState>Nenhum prazo em aberto.</EmptyState>
            ) : (
                <DeadlinesTable deadlines={deadlines} reviews={publication_reviews} />
            )}
        </ErpLayout>
    );
}
