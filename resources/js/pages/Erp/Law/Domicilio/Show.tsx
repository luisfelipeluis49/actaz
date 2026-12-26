import { Head, Link, usePage } from '@inertiajs/react';

import { linkClass, Notice, SectionCard } from '../../../../components/deadlines/surface';
import {
    type Checklist,
    ChecklistSection,
    type Representative,
    RepresentativesSection,
} from '../../../../components/domicilio/ClientAuthorization';
import {
    type ClientDetail,
    CompanySection,
    type Credential,
    CredentialsSection,
    MonitoringSection,
} from '../../../../components/domicilio/ClientSettings';
import { CommunicationsTable, label, NATURE, type CommunicationRow } from '../../../../components/domicilio/shared';
import { formatIsoDateBR, formatTimestampBR } from '../../../../i18n/cases';
import ErpLayout from '../../../../layouts/ErpLayout';
import FlashToast from '../../../../components/FlashToast';

interface Props {
    firm: { id: number; name: string };
    client: ClientDetail;
    checklist: Checklist;
    representatives: Representative[];
    credential: Credential;
    members: { id: number; name: string }[];
    communications: CommunicationRow[];
    can_manage: boolean;
}

function BackToClients() {
    return (
        <Link href="/erp/juridico/domicilio" className={linkClass}>
            ← Domicílio Judicial Eletrônico
        </Link>
    );
}

function ClientFacts({ client }: { client: ClientDetail }) {
    return (
        <>
            CNPJ {client.cnpj} · {label(NATURE, client.legal_nature)}
            {client.last_listed_at && ` · última consulta em ${formatTimestampBR(client.last_listed_at)}`}
            {client.contract_ended_on && ` · contrato encerrado em ${formatIsoDateBR(client.contract_ended_on)}`}
        </>
    );
}

/** Authorization, representatives, credentials and the switches of one client company. */
function ClientSettingsSections(props: Props) {
    const { client, credential, can_manage } = props;
    const base = `/erp/juridico/domicilio/${client.id}`;
    const errors = usePage<{ errors: Record<string, string> }>().props.errors ?? {};
    return (
        <>
            <ChecklistSection clientId={client.id} checklist={props.checklist} canManage={can_manage} />
            <RepresentativesSection
                base={base}
                representatives={props.representatives}
                members={props.members}
                canManage={can_manage}
            />
            <CredentialsSection
                base={base}
                credential={credential}
                canManage={can_manage}
                connectionError={errors.connection}
            />
            {can_manage && <MonitoringSection base={base} client={client} error={errors.enabled} />}
            {can_manage && <CompanySection base={base} client={client} />}
        </>
    );
}

/** One client company in the Domicílio: checklist (J1), representatives, credentials, monitoring and communications. */
export default function DomicilioShow(props: Props) {
    const { firm, client, communications } = props;
    return (
        <ErpLayout
            firmName={firm.name}
            title={client.legal_name}
            lead={<BackToClients />}
            description={<ClientFacts client={client} />}
        >
            <Head title={`${client.legal_name} — Domicílio — ActaZ`} />
            <FlashToast />
            {client.last_list_error && (
                <Notice tone="danger" role="alert" className="mb-6">
                    Falha na última consulta: {client.last_list_error}
                </Notice>
            )}

            <ClientSettingsSections {...props} />

            <SectionCard id="communications" title="Comunicações">
                <CommunicationsTable
                    rows={communications}
                    caption={`Comunicações de ${client.legal_name}`}
                    showClient={false}
                />
            </SectionCard>
        </ErpLayout>
    );
}
