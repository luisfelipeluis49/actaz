import { Head, Link } from '@inertiajs/react';

import { buttonClasses } from '@/components/ui';

import CaseStatusBadge from '../../../../components/erp/CaseStatusBadge';
import CaseCourtEvents from '../../../../components/hearings/CaseCourtEvents';
import CaseSummary, { type CaseView } from '../../../../components/law/cases/CaseSummary';
import CaseTabs from '../../../../components/law/cases/CaseTabs';
import {
    ActivitySection,
    type ActivityRow,
    type DeadlineRow,
    DeadlinesSection,
    type TaskRow,
    TasksSection,
} from '../../../../components/law/cases/CaseWork';
import { Detail, Section } from '../../../../components/law/cases/DossierParts';
import FlashStatus from '../../../../components/law/cases/FlashStatus';
import CaseConfidentialityPanel, { type Confidentiality } from '../../../../components/law/CaseConfidentialityPanel';
import CaseDocumentRequirements, {
    type CaseContactOption,
    type CaseVaultOption,
    type DocumentRequirementView,
    type ExpectedKindOption,
} from '../../../../components/law/CaseDocumentRequirements';
import CaseMovements from '../../../../components/law/CaseMovements';
import CaseOutcomePanel from '../../../../components/law/CaseOutcomePanel';
import CasePortalPanel, { type PortalPublicationRow } from '../../../../components/law/CasePortalPanel';
import CaseActExplanationsSection, {
    type CaseActExplanationView,
    type ExplainableActView,
} from '../../../../components/law/explanations/CaseActExplanationsSection';
import CaseFilingPackagesSection from '../../../../components/law/filing/CaseFilingPackagesSection';
import type { DossierPackageSummary } from '../../../../components/law/filing/types';
import StfLawyersNote from '../../../../components/law/StfLawyersNote';
import CaseStallPeriods from '../../../../components/stagnation/CaseStallPeriods';
import { caseTypeLabels, labelFor } from '../../../../i18n/cases';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    can_manage: boolean;
    can_log_expenses: boolean;
    can_view_fees: boolean;
    can_validate_documents: boolean;
    ai_validation_enabled: boolean;
    document_expected_kinds: ExpectedKindOption[];
    document_requirements: DocumentRequirementView[];
    case_contacts: CaseContactOption[];
    case_vault_documents: CaseVaultOption[];
    practice_areas: { value: string; label: string }[];
    legal_case: CaseView;
    client: {
        id: number;
        name: string;
        email: string | null;
        phone: string | null;
    } | null;
    responsible: { id: number; name: string } | null;
    deadlines: DeadlineRow[];
    tasks: TaskRow[];
    activity: ActivityRow[];
    confidentiality: Confidentiality;
    can_manage_portal: boolean;
    portal_enabled: boolean;
    portal_status_summary: string | null;
    portal_publications: PortalPublicationRow[];
    filing_packages?: DossierPackageSummary[];
    act_explanations?: CaseActExplanationView[];
    explainable_acts?: ExplainableActView[];
}

function CaseHeader({ legalCase: c, canManage }: { legalCase: CaseView; canManage: boolean }) {
    return (
        <div className="mb-6 flex flex-wrap items-center justify-between gap-3">
            <div className="flex flex-wrap items-center gap-3 text-sm text-foreground-muted">
                <CaseStatusBadge status={c.status} />
                <span>{labelFor(caseTypeLabels, c.case_type)}</span>
                {c.case_type === 'judicial' && (
                    <span className="font-mono tabular-nums">{c.case_number ?? 'Sem número CNJ'}</span>
                )}
            </div>
            <div className="flex gap-2">
                <Link href="/erp/juridico/processos" className={buttonClasses('secondary')}>
                    Voltar à lista
                </Link>
                {canManage && (
                    <Link href={`/erp/juridico/cases/${c.id}/editar`} className={buttonClasses('primary')}>
                        Editar
                    </Link>
                )}
            </div>
        </div>
    );
}

function PartiesSection({ client, opposingParty }: { client: Props['client']; opposingParty: string | null }) {
    return (
        <Section title="Cliente e partes" id="case-parties">
            <dl className="space-y-4">
                <Detail label="Cliente">
                    {client ? (
                        <>
                            <span className="font-medium">{client.name}</span>
                            {client.email && <span className="block text-foreground-muted">{client.email}</span>}
                            {client.phone && <span className="block text-foreground-muted">{client.phone}</span>}
                        </>
                    ) : (
                        'Não vinculado'
                    )}
                </Detail>
                <Detail label="Parte contrária">{opposingParty ?? '—'}</Detail>
            </dl>
        </Section>
    );
}

/** Main column: summary, deadlines, tasks and the case-linked modules (#29, #30, #70, #71, #106). */
function MainColumn(props: Props) {
    const { legal_case: c } = props;
    const judicial = c.case_type === 'judicial';
    const areaLabels = Object.fromEntries(props.practice_areas.map((area) => [area.value, area.label]));
    return (
        <div className="space-y-6 lg:col-span-2">
            <CaseSummary legalCase={c} areaLabels={areaLabels} responsibleName={props.responsible?.name ?? null} />
            <DeadlinesSection deadlines={props.deadlines} />
            <TasksSection tasks={props.tasks} />
            <StfLawyersNote caseNumber={c.case_number} />
            <CaseDocumentRequirements
                caseId={c.id}
                canValidate={props.can_validate_documents}
                aiEnabled={props.ai_validation_enabled}
                expectedKinds={props.document_expected_kinds}
                requirements={props.document_requirements}
                contacts={props.case_contacts}
                vaultDocuments={props.case_vault_documents}
            />
            {(judicial || (props.filing_packages?.length ?? 0) > 0) && (
                <CaseFilingPackagesSection caseId={c.id} packages={props.filing_packages ?? []} />
            )}
            <CaseCourtEvents caseId={c.id} />
            {judicial && <CaseMovements caseId={c.id} />}
            <CaseActExplanationsSection
                caseId={c.id}
                isSealed={props.confidentiality.is_sealed || props.confidentiality.strict_seal}
                canManage={props.can_manage}
                explanations={props.act_explanations}
                explainableActs={props.explainable_acts}
            />
            {judicial && <CaseStallPeriods caseId={c.id} />}
            <CaseOutcomePanel caseId={c.id} legalCase={c} canManage={props.can_manage} />
        </div>
    );
}

/** Side column: confidentiality, client portal, parties and the activity log. */
function SideColumn(props: Props) {
    const { legal_case: c, confidentiality } = props;
    return (
        <div className="space-y-6">
            <CaseConfidentialityPanel caseId={c.id} confidentiality={confidentiality} />
            <CasePortalPanel
                caseId={c.id}
                isSealed={confidentiality.is_sealed}
                canManagePortal={props.can_manage_portal}
                portalEnabled={props.portal_enabled}
                portalStatusSummary={props.portal_status_summary}
                deadlines={props.deadlines}
                publications={props.portal_publications}
                requirements={props.document_requirements}
            />
            <PartiesSection client={props.client} opposingParty={c.opposing_party} />
            <ActivitySection activity={props.activity} />
        </div>
    );
}

export default function Show(props: Props) {
    const { firm, legal_case, can_manage, can_log_expenses, can_view_fees } = props;
    return (
        <ErpLayout firmName={firm.name} title={legal_case.title}>
            <Head title={`${legal_case.title} — ActaZ`} />
            <FlashStatus />
            <CaseHeader legalCase={legal_case} canManage={can_manage} />
            <CaseTabs
                caseId={legal_case.id}
                current="processo"
                showExpenses={can_log_expenses}
                showFees={can_view_fees}
            />
            <div className="grid gap-6 lg:grid-cols-3">
                <MainColumn {...props} />
                <SideColumn {...props} />
            </div>
        </ErpLayout>
    );
}
