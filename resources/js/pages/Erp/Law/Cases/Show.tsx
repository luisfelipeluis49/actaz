import { Head, Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { buttonClasses, cn, Notice } from '@/components/ui';

import CaseCourtEvents from '../../../../components/hearings/CaseCourtEvents';
import type { CourtEventsSection } from '../../../../components/hearings/types';
import AccessLog from '../../../../components/law/cases/AccessLog';
import CaseAccessPanel, { type CaseAccess } from '../../../../components/law/cases/CaseAccessPanel';
import CaseActivity, { type ActivityRow } from '../../../../components/law/cases/CaseActivity';
import CaseCalendar, { CountedElsewhere } from '../../../../components/law/cases/CaseCalendar';
import {
    CaseActions,
    CaseIdentity,
    newDeadlinePath,
    useCanAddDeadline,
} from '../../../../components/law/cases/CaseHeader';
import CaseConflicts, { CaseConflictNotice } from '../../../../components/law/cases/CaseConflicts';
import CaseParties, { type CaseClient, ClientName } from '../../../../components/law/cases/CaseParties';
import CaseParts, { type CasePart } from '../../../../components/law/cases/CaseParts';
import CaseSummary, { type CaseView } from '../../../../components/law/cases/CaseSummary';
import CaseTabs from '../../../../components/law/cases/CaseTabs';
import {
    type DeadlineRow,
    DeadlinesSection,
    isOpenDeadline,
    isOpenTask,
    type TaskRow,
    TasksSection,
} from '../../../../components/law/cases/CaseWork';
import FlashToast from '../../../../components/law/cases/FlashToast';
import {
    type CaseConflictsModel,
    type ConflictStatus,
    useCaseConflicts,
} from '../../../../components/law/cases/useCaseConflicts';
import NextSteps from '../../../../components/law/cases/NextSteps';
import type { CaseReleases } from '../../../../components/law/cases/PortalReleases';
import CaseConfidentialityPanel, { type Confidentiality } from '../../../../components/law/CaseConfidentialityPanel';
import CaseDocumentRequirements, {
    type CaseContactOption,
    type CaseVaultOption,
    type DocumentRequirementView,
    type ExpectedKindOption,
} from '../../../../components/law/CaseDocumentRequirements';
import CaseMovements, { type ProcessMonitoringSection } from '../../../../components/law/CaseMovements';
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
import { unreadableText } from '../../../../i18n/unreadable';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    can_manage: boolean;
    conflict_status?: ConflictStatus;
    conflict_client_merged?: boolean;
    conflict_frequent_parties?: string[];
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
    client: CaseClient | null;
    responsible: { id: number; name: string } | null;
    deadlines: DeadlineRow[];
    tasks: TaskRow[];
    activity: ActivityRow[];
    confidentiality: Confidentiality;
    /** Who sees the case; absent for a sealed one, which has `confidentiality`. */
    access?: CaseAccess | null;
    can_generate_documents?: boolean;
    can_manage_portal: boolean;
    portal_enabled: boolean;
    portal_status_summary: string | null;
    portal_summary_unreadable: boolean;
    portal_publications: PortalPublicationRow[];
    portal_releases?: CaseReleases | null;
    filing_packages?: DossierPackageSummary[];
    act_explanations?: CaseActExplanationView[];
    explainable_acts?: ExplainableActView[];
}

const isJudicial = ({ legal_case }: Props) => legal_case.case_type === 'judicial';

/** Two matters next to each other where there is room, unless one of them has a list to show. */
function SideBySide({ stacked = false, children }: { stacked?: boolean; children: ReactNode }) {
    return (
        <div
            className={cn(
                'grid items-start gap-6 empty:hidden',
                !stacked && '@3xl:grid-cols-2 @3xl:[&>*:only-child]:col-span-full',
            )}
        >
            {children}
        </div>
    );
}

/** What happens next leads; then what is known about the case, and how it ended. */
function Overview({ courtEvents, ...props }: Props & { courtEvents?: CourtEventsSection }) {
    const { legal_case: c, deadlines, practice_areas, responsible } = props;
    const canAddDeadline = useCanAddDeadline(c.status);
    return (
        <>
            <CountedElsewhere />
            <NextSteps
                deadlines={deadlines}
                tasks={props.tasks}
                courtDates={courtEvents ?? { hearings: [], examinations: [] }}
                action={
                    canAddDeadline && (
                        <Link href={newDeadlinePath(c.id)} className={buttonClasses('secondary', 'sm')}>
                            Cadastrar prazo
                        </Link>
                    )
                }
            />
            <StfLawyersNote caseNumber={c.case_number} />
            <CaseSummary
                legalCase={c}
                areaLabels={Object.fromEntries(practice_areas.map(({ value, label }) => [value, label]))}
                responsibleName={responsible?.name ?? null}
            >
                <CaseOutcomePanel caseId={c.id} legalCase={c} canManage={props.can_manage} />
            </CaseSummary>
        </>
    );
}

/** What happened: at the court, what the client was told about it, and in the office (#70, #106, #220). */
function History(props: Props) {
    const { legal_case: c, confidentiality } = props;
    return (
        <>
            {isJudicial(props) && <CaseMovements caseId={c.id} />}
            <SideBySide stacked={Boolean(props.act_explanations?.length)}>
                <CaseActExplanationsSection
                    caseId={c.id}
                    isSealed={confidentiality.is_sealed || confidentiality.strict_seal}
                    canManage={props.can_manage}
                    explanations={props.act_explanations}
                    explainableActs={props.explainable_acts}
                />
                {isJudicial(props) && <CaseStallPeriods caseId={c.id} />}
            </SideBySide>
            <CaseActivity activity={props.activity} />
        </>
    );
}

function Documents(props: Props) {
    const { legal_case: c, filing_packages: packages = [] } = props;
    return (
        <SideBySide stacked={props.document_requirements.length > 0}>
            <CaseDocumentRequirements
                caseId={c.id}
                canValidate={props.can_validate_documents}
                aiEnabled={props.ai_validation_enabled}
                expectedKinds={props.document_expected_kinds}
                requirements={props.document_requirements}
                contacts={props.case_contacts}
                clientId={props.client?.id}
                vaultDocuments={props.case_vault_documents}
            />
            {(isJudicial(props) || packages.length > 0) && (
                <CaseFilingPackagesSection caseId={c.id} packages={packages} />
            )}
        </SideBySide>
    );
}

/** What the client sees, and who may see the case. Secrecy leads when the case is sealed. */
function PortalAndSecrecy(props: Props) {
    const { legal_case: c, confidentiality, access } = props;
    const { auth } = usePage<{ auth?: { user?: { id?: number } | null } }>().props;
    const portal = (
        <CasePortalPanel
            caseId={c.id}
            isSealed={confidentiality.is_sealed}
            canManagePortal={props.can_manage_portal}
            portalEnabled={props.portal_enabled}
            portalStatusSummary={props.portal_status_summary}
            summaryUnreadable={props.portal_summary_unreadable}
            deadlines={props.deadlines}
            publications={props.portal_publications}
            requirements={props.document_requirements}
            releases={props.portal_releases}
        />
    );
    const secrecy = <CaseConfidentialityPanel caseId={c.id} confidentiality={confidentiality} />;
    if (!confidentiality.is_sealed) {
        return (
            <SideBySide stacked={props.portal_enabled}>
                {access && <CaseAccessPanel caseId={c.id} access={access} userId={auth?.user?.id} />}
                <div className="min-w-0 space-y-6">
                    {portal}
                    {secrecy}
                </div>
            </SideBySide>
        );
    }
    return (
        <SideBySide>
            {secrecy}
            <div className="min-w-0 space-y-6">
                {portal}
                <AccessLog views={confidentiality.views} />
            </div>
        </SideBySide>
    );
}

function workPart({ legal_case, deadlines, tasks }: Props): CasePart {
    return {
        id: 'prazos',
        label: 'Prazos e tarefas',
        count: deadlines.filter(isOpenDeadline).length + tasks.filter(isOpenTask).length,
        content: (
            <>
                <SideBySide>
                    <DeadlinesSection deadlines={deadlines} />
                    <TasksSection tasks={tasks} />
                </SideBySide>
                <CaseCalendar caseId={legal_case.id} />
            </>
        ),
    };
}

function courtPart({ legal_case }: Props): CasePart {
    return {
        id: 'audiencias',
        label: 'Audiências',
        content: (
            <SideBySide>
                <CaseCourtEvents caseId={legal_case.id} />
            </SideBySide>
        ),
    };
}

/** The parts of the case, in the order people look for them. The row of names comes from the same list. */
function usePartsOf(props: Props, conflicts: CaseConflictsModel): CasePart[] {
    const { legal_case: c } = props;
    const { court_events, process_monitoring } = usePage<{
        court_events?: CourtEventsSection;
        process_monitoring?: ProcessMonitoringSection;
    }>().props;
    return [
        { id: 'resumo', label: 'Resumo', content: <Overview {...props} courtEvents={court_events} /> },
        {
            id: 'andamentos',
            label: isJudicial(props) ? 'Andamentos' : 'Histórico',
            count: process_monitoring?.monitor?.new_count,
            content: <History {...props} />,
        },
        workPart(props),
        ...(court_events ? [courtPart(props)] : []),
        { id: 'documentos', label: 'Documentos', content: <Documents {...props} /> },
        {
            id: 'partes',
            label: 'Partes',
            content: (
                <>
                    <CaseParties
                        client={props.client}
                        opposingParty={c.opposing_party}
                        unreadable={c.has_unreadable_text}
                        polo={c.client_polo}
                    />
                    <CaseConflicts
                        conflicts={conflicts}
                        canManage={props.can_manage}
                        frequent={props.conflict_frequent_parties}
                    />
                </>
            ),
        },
        { id: 'portal', label: 'Portal e sigilo', content: <PortalAndSecrecy {...props} /> },
    ];
}

function Identity({ legal_case, client, confidentiality, access }: Props) {
    return (
        <CaseIdentity
            legalCase={legal_case}
            sealed={confidentiality.is_sealed}
            level={access?.level}
            client={
                client && (
                    <span>
                        Cliente: <ClientName client={client} />
                    </span>
                )
            }
        />
    );
}

export default function Show(props: Props) {
    const { firm, legal_case: c, confidentiality } = props;
    const conflicts = useCaseConflicts(c.id, props.conflict_status ?? null, props.conflict_client_merged);
    const parts = usePartsOf(props, conflicts);
    return (
        <ErpLayout
            firmName={firm.name}
            title={c.title}
            description={<Identity {...props} />}
            actions={
                <CaseActions
                    legalCase={c}
                    canManage={props.can_manage}
                    canGenerate={props.can_generate_documents}
                    confidentiality={confidentiality}
                />
            }
        >
            <Head title={`${c.title} — ActaZ`} />
            <FlashToast />
            <CaseTabs
                caseId={c.id}
                current="processo"
                showExpenses={props.can_log_expenses}
                showFees={props.can_view_fees}
            />
            {c.has_unreadable_text && (
                <Notice tone="warning" title={unreadableText.caseTitle} className="mb-6">
                    <p>{unreadableText.caseShow}</p>
                    {c.case_type === 'judicial' && <p className="mt-2">{unreadableText.caseNotSearched}</p>}
                </Notice>
            )}
            <CaseConflictNotice {...conflicts} />
            <CaseParts label="Partes do processo" parts={parts} />
        </ErpLayout>
    );
}
