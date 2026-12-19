import { Form, Head, Link } from '@inertiajs/react';

import { linkClass, SectionCard } from '../../../../components/deadlines/surface';
import {
    ALERT,
    CommunicationsTable,
    label,
    NATURE,
    Toast,
    type CommunicationRow,
} from '../../../../components/domicilio/shared';
import { Badge, Button, FormField, Input, Select } from '../../../../components/ui';
import { formatTimestampBR } from '../../../../i18n/cases';
import ErpLayout from '../../../../layouts/ErpLayout';

interface ClientRow {
    id: number;
    legal_name: string;
    cnpj: string;
    legal_nature: string;
    checklist_complete: boolean;
    monitoring_enabled: boolean;
    has_credentials: boolean;
    representatives: number;
    last_listed_at: string | null;
    last_list_error: string | null;
    contract_ended_on: string | null;
}

interface Props {
    firm: { id: number; name: string };
    clients: ClientRow[];
    alerts: CommunicationRow[];
    communications: CommunicationRow[];
    contacts: { id: number; name: string }[];
    can_manage: boolean;
    sync_enabled: boolean;
}

function AlertsSection({ alerts }: { alerts: CommunicationRow[] }) {
    if (alerts.length === 0) {
        return null;
    }
    return (
        <section
            aria-labelledby="domicilio-alerts"
            className="mb-6 rounded-card border border-danger bg-danger-subtle p-6 text-danger-emphasis"
        >
            <h2 id="domicilio-alerts" className="mb-3 font-serif text-xl">
                Alertas ({alerts.length})
            </h2>
            <ul className="space-y-2 text-sm">
                {alerts.map((alert) => (
                    <li key={alert.id}>
                        <Link
                            href={`/erp/juridico/domicilio/comunicacoes/${alert.id}`}
                            className="ax-focus-ring rounded-sm font-medium underline underline-offset-2"
                        >
                            {alert.type_label} — {alert.client_name}
                        </Link>
                        : {label(ALERT, alert.alert_kind)}
                    </li>
                ))}
            </ul>
        </section>
    );
}

function ClientStatus({ client }: { client: ClientRow }) {
    return (
        <ul className="flex flex-wrap gap-2" aria-label="Situação">
            <li>
                <Badge tone={client.checklist_complete ? 'success' : 'warning'}>
                    {client.checklist_complete ? 'Autorização completa' : 'Autorização pendente'}
                </Badge>
            </li>
            <li>
                <Badge tone={client.has_credentials ? 'success' : 'neutral'}>
                    {client.has_credentials ? 'Credenciais cadastradas' : 'Sem credenciais'}
                </Badge>
            </li>
            <li>
                <Badge tone={!client.contract_ended_on && client.monitoring_enabled ? 'info' : 'neutral'}>
                    {client.contract_ended_on
                        ? 'Contrato encerrado'
                        : client.monitoring_enabled
                          ? 'Monitoramento ligado'
                          : 'Monitoramento desligado'}
                </Badge>
            </li>
        </ul>
    );
}

function ClientItem({ client }: { client: ClientRow }) {
    return (
        <li className="flex flex-wrap items-start justify-between gap-2 py-3 text-sm">
            <div>
                <Link href={`/erp/juridico/domicilio/${client.id}`} className={linkClass}>
                    {client.legal_name}
                </Link>
                <p className="text-xs text-foreground-muted">
                    CNPJ {client.cnpj} · {label(NATURE, client.legal_nature)} · {client.representatives}{' '}
                    representante(s)
                    {client.last_listed_at && ` · última consulta em ${formatTimestampBR(client.last_listed_at)}`}
                </p>
                {client.last_list_error && (
                    <p className="text-xs text-danger">Falha na última consulta: {client.last_list_error}</p>
                )}
            </div>
            <ClientStatus client={client} />
        </li>
    );
}

function NewClientFields({ contacts, errors }: { contacts: Props['contacts']; errors: Record<string, string> }) {
    return (
        <>
            <FormField id="new-contact_id" label="Cliente" error={errors.contact_id}>
                <Select name="contact_id" defaultValue="" placeholder="Selecione">
                    {contacts.map((c) => (
                        <option key={c.id} value={c.id}>
                            {c.name}
                        </option>
                    ))}
                </Select>
            </FormField>
            <FormField id="new-cnpj" label="CNPJ" error={errors.cnpj}>
                <Input name="cnpj" inputMode="numeric" autoComplete="off" />
            </FormField>
            <FormField id="new-legal_name" label="Razão social" error={errors.legal_name}>
                <Input name="legal_name" autoComplete="off" />
            </FormField>
            <FormField
                id="new-legal_nature"
                label="Natureza jurídica"
                error={errors.legal_nature}
                hint="Empresas públicas e sociedades de economia mista são de direito privado."
            >
                <Select name="legal_nature" defaultValue="private">
                    <option value="private">Pessoa jurídica de direito privado</option>
                    <option value="public">Pessoa jurídica de direito público</option>
                </Select>
            </FormField>
        </>
    );
}

function NewClientSection({ contacts }: { contacts: Props['contacts'] }) {
    return (
        <SectionCard id="domicilio-new" title="Cadastrar empresa" className="mb-6">
            <Form
                action="/erp/juridico/domicilio"
                method="post"
                options={{ preserveScroll: true }}
                className="grid gap-4 md:grid-cols-2"
                noValidate
            >
                {({ errors, processing }) => (
                    <>
                        <NewClientFields contacts={contacts} errors={errors} />
                        <div className="md:col-span-2">
                            <Button type="submit" disabled={processing}>
                                {processing ? 'Salvando…' : 'Cadastrar empresa'}
                            </Button>
                        </div>
                    </>
                )}
            </Form>
        </SectionCard>
    );
}

function ClientsSection({ clients }: { clients: ClientRow[] }) {
    return (
        <SectionCard id="domicilio-clients" title="Empresas clientes" className="mb-6">
            {clients.length === 0 ? (
                <p className="text-sm text-foreground-muted">Nenhuma empresa cadastrada.</p>
            ) : (
                <ul className="divide-y divide-border">
                    {clients.map((client) => (
                        <ClientItem key={client.id} client={client} />
                    ))}
                </ul>
            )}
        </SectionCard>
    );
}

/** Jurídico > Domicílio Eletrônico: client companies and their communications (#82). */
export default function DomicilioIndex({
    firm,
    clients,
    alerts,
    communications,
    contacts,
    can_manage,
    sync_enabled,
}: Props) {
    return (
        <ErpLayout firmName={firm.name} title="Domicílio Judicial Eletrônico">
            <Head title="Domicílio Judicial Eletrônico — ActaZ" />
            <Toast />
            <p className="mb-6 max-w-3xl text-sm text-foreground-muted">
                Acompanhe as citações e intimações enviadas às empresas clientes pelo Domicílio Judicial Eletrônico. A
                listagem traz só os dados da comunicação; abrir o teor registra ciência em nome da empresa e inicia o
                prazo.
                {!sync_enabled && ' A consulta automática está desligada neste ambiente.'}
            </p>
            <AlertsSection alerts={alerts} />
            <ClientsSection clients={clients} />
            {can_manage && <NewClientSection contacts={contacts} />}
            <SectionCard id="domicilio-communications" title="Comunicações">
                <CommunicationsTable rows={communications} caption="Comunicações do Domicílio" showClient />
            </SectionCard>
        </ErpLayout>
    );
}
