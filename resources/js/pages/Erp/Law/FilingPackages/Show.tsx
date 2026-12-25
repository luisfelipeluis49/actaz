import { Head, Link, router, usePage } from '@inertiajs/react';
import { useEffect } from 'react';

import { linkClass } from '../../../../components/deadlines/surface';
import AttachmentsPanel from '../../../../components/law/filing/AttachmentsPanel';
import { AttemptsPanel, CancelPackage } from '../../../../components/law/filing/AttemptsPanel';
import { CourtBadge, FilingStatusBadge } from '../../../../components/law/filing/badges';
import BotFilingPanel from '../../../../components/law/filing/BotFilingPanel';
import ConfirmationPanel from '../../../../components/law/filing/ConfirmationPanel';
import CourtPreflightPanel from '../../../../components/law/filing/CourtPreflightPanel';
import FilingNotices from '../../../../components/law/filing/FilingNotices';
import ReceiptPanel from '../../../../components/law/filing/ReceiptPanel';
import type {
    AttachmentView,
    AttemptView,
    AvailableDocument,
    BotFilingView,
    CourtProfile,
    LinkedDeadline,
    OptionItem,
    PackageDetail,
} from '../../../../components/law/filing/types';
import WorkflowSteps from '../../../../components/law/filing/WorkflowSteps';
import { canCancel, type FilingAccess, isEditable } from '../../../../components/law/filing/workflow';
import { Badge } from '../../../../components/ui';
import { FILING_BASE, filingText as t } from '../../../../i18n/filingPackages';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    package: PackageDetail;
    court_profile: CourtProfile;
    linked_deadline: LinkedDeadline | null;
    attachments: AttachmentView[];
    available_documents: AvailableDocument[];
    attempts: AttemptView[];
    attachment_roles: OptionItem[];
    can_manage: boolean;
    can_double_check: boolean;
    /** Automated PJe filing (#359); absent on older payloads. */
    bot_filing?: BotFilingView | null;
}

function useAccess(props: Props): FilingAccess {
    const { auth } = usePage<{ auth?: { user?: { id?: number } | null } }>().props;
    return {
        canManage: props.can_manage,
        canDoubleCheck: props.can_double_check,
        currentUserId: auth?.user?.id ?? null,
    };
}

function PackageIdentity({ pkg }: { pkg: PackageDetail }) {
    return (
        <div className="space-y-2">
            <div className="flex flex-wrap items-center gap-2">
                <FilingStatusBadge status={pkg.status} label={pkg.status_label} />
                <CourtBadge label={pkg.court_label} code={pkg.court_code} system={pkg.court_system} />
                {pkg.case_is_sealed && <Badge tone="warning">{t.sealed}</Badge>}
            </div>
            <p>
                <Link href={`/erp/juridico/cases/${pkg.legal_case_id}`} className={linkClass}>
                    {pkg.case_title}
                </Link>{' '}
                · <span className="font-mono tabular-nums">{pkg.cnj_number}</span> · {pkg.petition_kind_label}
            </p>
        </div>
    );
}

function Panels(props: Props & { access: FilingAccess; editable: boolean }) {
    const { package: pkg, access, editable } = props;
    return (
        <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
            <div className="space-y-6">
                <CourtPreflightPanel
                    pkg={pkg}
                    profile={props.court_profile}
                    deadline={props.linked_deadline}
                    editable={editable}
                />
                <AttachmentsPanel
                    packageId={pkg.id}
                    attachments={props.attachments}
                    documents={props.available_documents}
                    roles={props.attachment_roles}
                    editable={editable}
                    confirmed={Boolean(pkg.confirmed_at)}
                />
            </div>
            <div className="space-y-6">
                <ConfirmationPanel pkg={pkg} access={access} />
                <BotFilingPanel pkg={pkg} access={access} bot={props.bot_filing} />
                <ReceiptPanel pkg={pkg} access={access} />
            </div>
        </div>
    );
}

const SUBMITTING_POLL_MS = 3000;

function useSubmittingPoll(status: string) {
    useEffect(() => {
        if (status !== 'submitting') return;
        let inFlight = false;
        const tick = () => {
            if (inFlight || document.hidden) return;
            inFlight = true;
            router.reload({
                only: ['package', 'attempts', 'linked_deadline', 'bot_filing'],
                onFinish: () => {
                    inFlight = false;
                },
            });
        };
        const id = window.setInterval(tick, SUBMITTING_POLL_MS);
        const onVisible = () => {
            if (!document.hidden) tick();
        };
        document.addEventListener('visibilitychange', onVisible);
        return () => {
            window.clearInterval(id);
            document.removeEventListener('visibilitychange', onVisible);
        };
    }, [status]);
}

/** One assisted-filing package (#212): workflow, court pre-check, attachments, confirmation, receipt and audit. */
export default function Show(props: Props) {
    const { firm, package: pkg } = props;
    useSubmittingPoll(pkg.status);
    const access = useAccess(props);
    const editable = isEditable(pkg, access);
    return (
        <ErpLayout
            firmName={firm.name}
            title={pkg.title}
            lead={
                <Link href={FILING_BASE} className={linkClass}>
                    {t.backToList}
                </Link>
            }
            description={<PackageIdentity pkg={pkg} />}
            actions={canCancel(pkg, access) && <CancelPackage packageId={pkg.id} revision={pkg.revision} />}
        >
            <Head title={`${pkg.title} — ActaZ`} />
            <FilingNotices />
            <WorkflowSteps pkg={pkg} />
            <Panels {...props} access={access} editable={editable} />
            <div className="mt-6">
                <AttemptsPanel attempts={props.attempts} />
            </div>
        </ErpLayout>
    );
}
