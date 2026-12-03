import { Form, Head, Link } from '@inertiajs/react';

import { buttonClass, controlClass, describedBy, Field } from '../../../../components/agenda/ui';
import {
    ALERT,
    CommunicationsTable,
    label,
    NATURE,
    Toast,
    type CommunicationRow,
} from '../../../../components/domicilio/shared';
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

            <p className="mb-6 max-w-3xl text-sm text-slate-600">
                Acompanhe as citações e intimações enviadas às empresas clientes pelo Domicílio Judicial Eletrônico. A
                listagem traz só os dados da comunicação; abrir o teor registra ciência em nome da empresa e inicia o
                prazo.
                {!sync_enabled && ' A consulta automática está desligada neste ambiente.'}
            </p>

            {alerts.length > 0 && (
                <section
                    aria-labelledby="domicilio-alerts"
                    className="mb-6 rounded-xl border border-red-200 bg-red-50 p-6"
                >
                    <h2 id="domicilio-alerts" className="mb-3 text-base font-semibold text-red-900">
                        Alertas ({alerts.length})
                    </h2>
                    <ul className="space-y-2 text-sm text-red-900">
                        {alerts.map((alert) => (
                            <li key={alert.id}>
                                <Link
                                    href={`/erp/juridico/domicilio/comunicacoes/${alert.id}`}
                                    className="font-medium underline underline-offset-2 focus-visible:outline-2 focus-visible:outline-red-600"
                                >
                                    {alert.type_label} — {alert.client_name}
                                </Link>
                                : {label(ALERT, alert.alert_kind)}
                            </li>
                        ))}
                    </ul>
                </section>
            )}

            <section
                aria-labelledby="domicilio-clients"
                className="mb-6 rounded-xl border border-slate-200 bg-white p-6"
            >
                <h2 id="domicilio-clients" className="mb-4 text-base font-semibold text-slate-900">
                    Empresas clientes
                </h2>
                {clients.length === 0 ? (
                    <p className="text-sm text-slate-600">Nenhuma empresa cadastrada.</p>
                ) : (
                    <ul className="divide-y divide-slate-100">
                        {clients.map((client) => (
                            <li
                                key={client.id}
                                className="flex flex-wrap items-start justify-between gap-2 py-3 text-sm"
                            >
                                <div>
                                    <Link
                                        href={`/erp/juridico/domicilio/${client.id}`}
                                        className="font-medium text-indigo-700 underline-offset-2 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                                    >
                                        {client.legal_name}
                                    </Link>
                                    <p className="text-xs text-slate-500">
                                        CNPJ {client.cnpj} · {label(NATURE, client.legal_nature)} ·{' '}
                                        {client.representatives} representante(s)
                                        {client.last_listed_at &&
                                            ` · última consulta em ${formatTimestampBR(client.last_listed_at)}`}
                                    </p>
                                    {client.last_list_error && (
                                        <p className="text-xs text-red-700">
                                            Falha na última consulta: {client.last_list_error}
                                        </p>
                                    )}
                                </div>
                                <ul className="flex flex-wrap gap-2 text-xs" aria-label="Situação">
                                    <li className="rounded bg-slate-100 px-2 py-1">
                                        {client.checklist_complete ? 'Autorização completa' : 'Autorização pendente'}
                                    </li>
                                    <li className="rounded bg-slate-100 px-2 py-1">
                                        {client.has_credentials ? 'Credenciais cadastradas' : 'Sem credenciais'}
                                    </li>
                                    <li className="rounded bg-slate-100 px-2 py-1">
                                        {client.contract_ended_on
                                            ? 'Contrato encerrado'
                                            : client.monitoring_enabled
                                              ? 'Monitoramento ligado'
                                              : 'Monitoramento desligado'}
                                    </li>
                                </ul>
                            </li>
                        ))}
                    </ul>
                )}
            </section>

            {can_manage && (
                <section
                    aria-labelledby="domicilio-new"
                    className="mb-6 rounded-xl border border-slate-200 bg-white p-6"
                >
                    <h2 id="domicilio-new" className="mb-4 text-base font-semibold text-slate-900">
                        Cadastrar empresa
                    </h2>
                    <Form
                        action="/erp/juridico/domicilio"
                        method="post"
                        options={{ preserveScroll: true }}
                        className="grid gap-4 md:grid-cols-2"
                        noValidate
                    >
                        {({ errors, processing }) => (
                            <>
                                <Field id="new-contact_id" label="Cliente" error={errors.contact_id}>
                                    <select
                                        id="new-contact_id"
                                        name="contact_id"
                                        defaultValue=""
                                        aria-invalid={Boolean(errors.contact_id)}
                                        aria-describedby={describedBy('new-contact_id', errors.contact_id)}
                                        className={controlClass}
                                    >
                                        <option value="">Selecione</option>
                                        {contacts.map((c) => (
                                            <option key={c.id} value={c.id}>
                                                {c.name}
                                            </option>
                                        ))}
                                    </select>
                                </Field>
                                <Field id="new-cnpj" label="CNPJ" error={errors.cnpj}>
                                    <input
                                        id="new-cnpj"
                                        name="cnpj"
                                        inputMode="numeric"
                                        autoComplete="off"
                                        aria-invalid={Boolean(errors.cnpj)}
                                        aria-describedby={describedBy('new-cnpj', errors.cnpj)}
                                        className={controlClass}
                                    />
                                </Field>
                                <Field id="new-legal_name" label="Razão social" error={errors.legal_name}>
                                    <input
                                        id="new-legal_name"
                                        name="legal_name"
                                        autoComplete="off"
                                        aria-invalid={Boolean(errors.legal_name)}
                                        aria-describedby={describedBy('new-legal_name', errors.legal_name)}
                                        className={controlClass}
                                    />
                                </Field>
                                <Field
                                    id="new-legal_nature"
                                    label="Natureza jurídica"
                                    error={errors.legal_nature}
                                    hint="Empresas públicas e sociedades de economia mista são de direito privado."
                                >
                                    <select
                                        id="new-legal_nature"
                                        name="legal_nature"
                                        defaultValue="private"
                                        aria-invalid={Boolean(errors.legal_nature)}
                                        aria-describedby={describedBy('new-legal_nature', errors.legal_nature, 'hint')}
                                        className={controlClass}
                                    >
                                        <option value="private">Pessoa jurídica de direito privado</option>
                                        <option value="public">Pessoa jurídica de direito público</option>
                                    </select>
                                </Field>
                                <div className="md:col-span-2">
                                    <button type="submit" disabled={processing} className={buttonClass.primary}>
                                        {processing ? 'Salvando…' : 'Cadastrar empresa'}
                                    </button>
                                </div>
                            </>
                        )}
                    </Form>
                </section>
            )}

            <section
                aria-labelledby="domicilio-communications"
                className="rounded-xl border border-slate-200 bg-white p-6"
            >
                <h2 id="domicilio-communications" className="mb-4 text-base font-semibold text-slate-900">
                    Comunicações
                </h2>
                <CommunicationsTable rows={communications} caption="Comunicações do Domicílio" showClient />
            </section>
        </ErpLayout>
    );
}
