import { Head, usePage } from '@inertiajs/react';

import A1OptInCard from '../../../../components/law/credentials/A1OptInCard';
import CredentialsTable from '../../../../components/law/credentials/CredentialsTable';
import EnrollSection from '../../../../components/law/credentials/EnrollSection';
import HomologationPanel, {
    type HomologationCourtView,
} from '../../../../components/law/credentials/HomologationPanel';
import MemberCpfPanel from '../../../../components/law/credentials/MemberCpfPanel';
import SecurityNotice from '../../../../components/law/credentials/SecurityNotice';
import type { CredentialView, MemberCpfView, UsageLogView } from '../../../../components/law/credentials/types';
import UsageLogTable from '../../../../components/law/credentials/UsageLogTable';
import FilingNotices from '../../../../components/law/filing/FilingNotices';
import { credentialsText as t } from '../../../../i18n/filingCredentials';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    firm_a1_custody_enabled: boolean;
    firm_a1_opted_in_at: string | null;
    is_admin: boolean;
    can_enroll: boolean;
    credentials: CredentialView[];
    usage_logs: UsageLogView[];
    cloud_a3_available?: boolean;
    pje_mni_enabled: boolean;
    pje_rpa_enabled: boolean;
    own_cpf_on_file: boolean;
    member_cpfs: MemberCpfView[];
    homologation_enabled?: boolean;
    homologation_courts?: HomologationCourtView[];
}

/** Errors shown next to their control inside the dialogs; the rest (e.g. `a1_custody`) go to the page alert. */
const INLINE_KEYS: ReadonlySet<string> = new Set([
    'acknowledged',
    'provider',
    'label',
    'subject_cn',
    'oab_masked',
    'issuer_cn',
    'serial_number',
    'expires_at',
    'credential_ref',
    'consent_accepted',
    'pin',
    'pfx',
    'user_id',
    'cpf',
]);

/** Certificate Custody Vault (#359, ADR 0079): firm A1 opt-in, enrollment, metadata table and usage trail. */
function useOwnActiveA1(credentials: Props['credentials']) {
    const { auth } = usePage<{ auth?: { user?: { id?: number } | null } }>().props;
    const currentUserId = auth?.user?.id ?? null;
    return credentials.filter(
        (c) => c.kind === 'a1_pfx' && c.status === 'active' && (currentUserId === null || c.user_id === currentUserId),
    );
}

export default function Index(props: Props) {
    const ownActiveA1 = useOwnActiveA1(props.credentials);
    const custody = {
        enabled: props.firm_a1_custody_enabled,
        optedInAt: props.firm_a1_opted_in_at,
        isAdmin: props.is_admin,
    };
    return (
        <ErpLayout firmName={props.firm.name} title={t.pageTitle} description={t.intro}>
            <Head title={`${t.pageTitle} — ActaZ`} />
            <FilingNotices inlineKeys={INLINE_KEYS} />
            <div className="space-y-6">
                <SecurityNotice />
                <div className="grid gap-6 lg:grid-cols-3">
                    <A1OptInCard custody={custody} />
                    <div className="lg:col-span-2">
                        <EnrollSection
                            canEnroll={props.can_enroll}
                            a1Enabled={props.firm_a1_custody_enabled}
                            ownCpfOnFile={props.own_cpf_on_file}
                            cloudA3Available={Boolean(props.cloud_a3_available)}
                        />
                    </div>
                </div>
                {props.is_admin && <MemberCpfPanel members={props.member_cpfs} />}
                {props.is_admin && (
                    <HomologationPanel
                        enabled={Boolean(props.homologation_enabled)}
                        courts={props.homologation_courts ?? []}
                        ownActiveA1={ownActiveA1}
                    />
                )}
                <CredentialsTable credentials={props.credentials} />
                <UsageLogTable logs={props.usage_logs} />
            </div>
        </ErpLayout>
    );
}
