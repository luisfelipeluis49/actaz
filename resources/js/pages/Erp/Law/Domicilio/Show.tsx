import { Form, Head, Link, router, usePage } from '@inertiajs/react';

import { buttonClass, controlClass, describedBy, Field } from '../../../../components/agenda/ui';
import {
    CommunicationsTable,
    label,
    NATURE,
    Toast,
    type CommunicationRow,
} from '../../../../components/domicilio/shared';
import { formatIsoDateBR, formatTimestampBR } from '../../../../i18n/cases';
import ErpLayout from '../../../../layouts/ErpLayout';

interface ChecklistItem {
    on: string | null;
    reference: string | null;
    signed_by: string | null;
    recorded_by: string | null;
}

interface Props {
    firm: { id: number; name: string };
    client: {
        id: number;
        legal_name: string;
        cnpj: string;
        legal_nature: string;
        monitoring_enabled: boolean;
        monitoring_changed_at: string | null;
        last_listed_at: string | null;
        last_list_error: string | null;
        listed_through: string | null;
        contract_ended_on: string | null;
    };
    checklist: {
        representation: ChecklistItem;
        authorization: ChecklistItem;
        dpa: ChecklistItem;
        complete: boolean;
    };
    representatives: {
        id: number;
        user_id: number;
        name: string;
        cpf: string;
        active: boolean;
    }[];
    credential: {
        present: boolean;
        tenant_known: boolean;
        tested_at: string | null;
        test_ok: boolean | null;
        updated_at: string | null;
    };
    members: { id: number; name: string }[];
    communications: CommunicationRow[];
    can_manage: boolean;
}

const ITEMS: {
    key: 'representation' | 'authorization' | 'dpa';
    title: string;
    help: string;
}[] = [
    {
        key: 'representation',
        title: '1. Credenciais e representantes no Domicílio',
        help: 'A empresa gerou as credenciais da API e cadastrou os CPFs dos advogados como representantes.',
    },
    {
        key: 'authorization',
        title: '2. Termo de autorização ou procuração com poderes expressos',
        help: 'Poderes específicos para receber citação e tomar ciência de intimações (art. 105 do CPC).',
    },
    {
        key: 'dpa',
        title: '3. Cláusula de tratamento de dados (DPA)',
        help: 'Autoriza o ActaZ a tratar os dados das comunicações como operador (LGPD).',
    },
];

function ChecklistForm({
    clientId,
    item,
    value,
}: {
    clientId: number;
    item: (typeof ITEMS)[number];
    value: ChecklistItem;
}) {
    const prefix = `checklist-${item.key}`;
    return (
        <Form
            action={`/erp/juridico/domicilio/${clientId}/checklist`}
            method="put"
            options={{ preserveScroll: true }}
            className="grid gap-3 md:grid-cols-3"
            noValidate
        >
            {({ errors, processing }) => (
                <>
                    <input type="hidden" name="item" value={item.key} />
                    <Field id={`${prefix}-on`} label="Data" error={errors.on}>
                        <input
                            id={`${prefix}-on`}
                            name="on"
                            type="date"
                            defaultValue={value.on ?? ''}
                            aria-invalid={Boolean(errors.on)}
                            aria-describedby={describedBy(`${prefix}-on`, errors.on)}
                            className={controlClass}
                        />
                    </Field>
                    <Field id={`${prefix}-reference`} label="Referência do documento" error={errors.reference}>
                        <input
                            id={`${prefix}-reference`}
                            name="reference"
                            defaultValue={value.reference ?? ''}
                            autoComplete="off"
                            aria-invalid={Boolean(errors.reference)}
                            aria-describedby={describedBy(`${prefix}-reference`, errors.reference)}
                            className={controlClass}
                        />
                    </Field>
                    {item.key === 'authorization' && (
                        <Field id={`${prefix}-signed_by`} label="Assinado por" error={errors.signed_by}>
                            <input
                                id={`${prefix}-signed_by`}
                                name="signed_by"
                                defaultValue={value.signed_by ?? ''}
                                autoComplete="off"
                                aria-invalid={Boolean(errors.signed_by)}
                                aria-describedby={describedBy(`${prefix}-signed_by`, errors.signed_by)}
                                className={controlClass}
                            />
                        </Field>
                    )}
                    <div className="flex items-end md:col-span-3">
                        <button type="submit" disabled={processing} className={buttonClass.secondary}>
                            Salvar item
                        </button>
                    </div>
                </>
            )}
        </Form>
    );
}

/** One client company in the Domicílio: checklist (J1), representatives, credentials, monitoring and communications. */
export default function DomicilioShow({
    firm,
    client,
    checklist,
    representatives,
    credential,
    members,
    communications,
    can_manage,
}: Props) {
    const base = `/erp/juridico/domicilio/${client.id}`;
    const errors = usePage<{ errors: Record<string, string> }>().props.errors ?? {};
    return (
        <ErpLayout firmName={firm.name} title={client.legal_name}>
            <Head title={`${client.legal_name} — Domicílio — ActaZ`} />
            <Toast />

            <p className="mb-4 text-sm">
                <Link href="/erp/juridico/domicilio" className="text-indigo-700 underline-offset-2 hover:underline">
                    ← Domicílio Judicial Eletrônico
                </Link>
            </p>
            <p className="mb-6 text-sm text-slate-600">
                CNPJ {client.cnpj} · {label(NATURE, client.legal_nature)}
                {client.last_listed_at && ` · última consulta em ${formatTimestampBR(client.last_listed_at)}`}
                {client.contract_ended_on && ` · contrato encerrado em ${formatIsoDateBR(client.contract_ended_on)}`}
            </p>
            {client.last_list_error && (
                <p
                    role="alert"
                    className="mb-6 rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-800"
                >
                    Falha na última consulta: {client.last_list_error}
                </p>
            )}

            <section aria-labelledby="checklist" className="mb-6 rounded-xl border border-slate-200 bg-white p-6">
                <h2 id="checklist" className="mb-1 text-base font-semibold text-slate-900">
                    Autorização da empresa
                </h2>
                <p className="mb-4 text-sm text-slate-600">
                    {checklist.complete
                        ? 'Os três itens estão registrados.'
                        : 'Os três itens são obrigatórios para ligar o monitoramento e abrir comunicações.'}
                </p>
                <ol className="space-y-5">
                    {ITEMS.map((item) => {
                        const value = checklist[item.key];
                        return (
                            <li key={item.key}>
                                <h3 className="text-sm font-medium text-slate-900">{item.title}</h3>
                                <p className="mb-2 text-xs text-slate-600">{item.help}</p>
                                <p className="mb-2 text-xs text-slate-700">
                                    {value.on
                                        ? `Registrado: ${formatIsoDateBR(value.on)} · ${value.reference ?? ''}${
                                              value.signed_by ? ` · assinado por ${value.signed_by}` : ''
                                          }${value.recorded_by ? ` · por ${value.recorded_by}` : ''}`
                                        : 'Pendente.'}
                                </p>
                                {can_manage && <ChecklistForm clientId={client.id} item={item} value={value} />}
                            </li>
                        );
                    })}
                </ol>
            </section>

            <section aria-labelledby="representatives" className="mb-6 rounded-xl border border-slate-200 bg-white p-6">
                <h2 id="representatives" className="mb-4 text-base font-semibold text-slate-900">
                    Representantes cadastrados no Domicílio
                </h2>
                {representatives.length === 0 ? (
                    <p className="mb-4 text-sm text-slate-600">Nenhum representante.</p>
                ) : (
                    <ul className="mb-4 divide-y divide-slate-100 text-sm">
                        {representatives.map((r) => (
                            <li key={r.id} className="flex items-center justify-between gap-2 py-2">
                                <span>
                                    {r.name} · CPF {r.cpf}
                                    {!r.active && ' · inativo'}
                                </span>
                                {can_manage && (
                                    <button
                                        type="button"
                                        className={buttonClass.small}
                                        onClick={() => {
                                            if (window.confirm(`Remover ${r.name} dos representantes?`)) {
                                                router.delete(`${base}/representantes/${r.id}`, {
                                                    preserveScroll: true,
                                                });
                                            }
                                        }}
                                    >
                                        Remover
                                    </button>
                                )}
                            </li>
                        ))}
                    </ul>
                )}
                {can_manage && (
                    <Form
                        action={`${base}/representantes`}
                        method="post"
                        options={{ preserveScroll: true }}
                        resetOnSuccess
                        className="grid gap-3 md:grid-cols-3"
                        noValidate
                    >
                        {({ errors, processing }) => (
                            <>
                                <Field id="rep-user_id" label="Membro da equipe" error={errors.user_id}>
                                    <select
                                        id="rep-user_id"
                                        name="user_id"
                                        defaultValue=""
                                        aria-invalid={Boolean(errors.user_id)}
                                        aria-describedby={describedBy('rep-user_id', errors.user_id)}
                                        className={controlClass}
                                    >
                                        <option value="">Selecione</option>
                                        {members.map((m) => (
                                            <option key={m.id} value={m.id}>
                                                {m.name}
                                            </option>
                                        ))}
                                    </select>
                                </Field>
                                <Field
                                    id="rep-cpf"
                                    label="CPF"
                                    error={errors.cpf}
                                    hint="O mesmo CPF cadastrado pela empresa no Domicílio."
                                >
                                    <input
                                        id="rep-cpf"
                                        name="cpf"
                                        inputMode="numeric"
                                        autoComplete="off"
                                        aria-invalid={Boolean(errors.cpf)}
                                        aria-describedby={describedBy('rep-cpf', errors.cpf, 'hint')}
                                        className={controlClass}
                                    />
                                </Field>
                                <div className="flex items-end">
                                    <button type="submit" disabled={processing} className={buttonClass.secondary}>
                                        Adicionar representante
                                    </button>
                                </div>
                            </>
                        )}
                    </Form>
                )}
            </section>

            <section aria-labelledby="credentials" className="mb-6 rounded-xl border border-slate-200 bg-white p-6">
                <h2 id="credentials" className="mb-1 text-base font-semibold text-slate-900">
                    Credenciais da API
                </h2>
                <p className="mb-4 text-sm text-slate-600">
                    {credential.present
                        ? `Cadastradas${credential.updated_at ? ` (atualizadas em ${formatTimestampBR(credential.updated_at)})` : ''}. Elas ficam criptografadas e não podem ser exibidas.`
                        : 'Não cadastradas.'}
                    {credential.tested_at &&
                        ` Último teste em ${formatTimestampBR(credential.tested_at)}: ${credential.test_ok ? 'funcionando' : 'falhou'}.`}
                </p>
                {can_manage && (
                    <>
                        <Form
                            action={`${base}/credenciais`}
                            method="put"
                            options={{ preserveScroll: true }}
                            resetOnSuccess
                            className="mb-4 grid gap-3 md:grid-cols-3"
                            noValidate
                        >
                            {({ errors, processing }) => (
                                <>
                                    <Field id="cred-client_id" label="client_id" error={errors.client_id}>
                                        <input
                                            id="cred-client_id"
                                            name="client_id"
                                            autoComplete="off"
                                            aria-invalid={Boolean(errors.client_id)}
                                            aria-describedby={describedBy('cred-client_id', errors.client_id)}
                                            className={controlClass}
                                        />
                                    </Field>
                                    <Field id="cred-client_secret" label="client_secret" error={errors.client_secret}>
                                        <input
                                            id="cred-client_secret"
                                            name="client_secret"
                                            type="password"
                                            autoComplete="new-password"
                                            aria-invalid={Boolean(errors.client_secret)}
                                            aria-describedby={describedBy('cred-client_secret', errors.client_secret)}
                                            className={controlClass}
                                        />
                                    </Field>
                                    <div className="flex items-end">
                                        <button type="submit" disabled={processing} className={buttonClass.secondary}>
                                            {credential.present ? 'Substituir credenciais' : 'Salvar credenciais'}
                                        </button>
                                    </div>
                                </>
                            )}
                        </Form>
                        {credential.present && (
                            <div className="flex flex-wrap gap-2">
                                <button
                                    type="button"
                                    className={buttonClass.secondary}
                                    onClick={() => router.post(`${base}/teste-conexao`, {}, { preserveScroll: true })}
                                >
                                    Testar conexão
                                </button>
                                <button
                                    type="button"
                                    className={buttonClass.danger}
                                    onClick={() => {
                                        if (
                                            window.confirm(
                                                'Revogar as credenciais? Elas serão apagadas e o monitoramento será desligado.',
                                            )
                                        ) {
                                            router.delete(`${base}/credenciais`, {
                                                preserveScroll: true,
                                            });
                                        }
                                    }}
                                >
                                    Revogar credenciais
                                </button>
                            </div>
                        )}
                        {errors.connection && (
                            <p role="alert" className="mt-2 text-xs text-red-700">
                                {errors.connection}
                            </p>
                        )}
                    </>
                )}
            </section>

            {can_manage && (
                <section aria-labelledby="monitoring" className="mb-6 rounded-xl border border-slate-200 bg-white p-6">
                    <h2 id="monitoring" className="mb-1 text-base font-semibold text-slate-900">
                        Monitoramento
                    </h2>
                    <p className="mb-4 text-sm text-slate-600">
                        {client.monitoring_enabled
                            ? 'Ligado: o ActaZ lista as comunicações desta empresa (sem abrir o teor).'
                            : 'Desligado.'}
                    </p>
                    <button
                        type="button"
                        disabled={Boolean(client.contract_ended_on)}
                        aria-describedby={errors.enabled ? 'monitoring-error' : undefined}
                        onClick={() =>
                            router.put(
                                `${base}/monitoramento`,
                                { enabled: !client.monitoring_enabled },
                                { preserveScroll: true },
                            )
                        }
                        className={client.monitoring_enabled ? buttonClass.secondary : buttonClass.primary}
                    >
                        {client.monitoring_enabled ? 'Desligar monitoramento' : 'Ligar monitoramento'}
                    </button>
                    {errors.enabled && (
                        <p id="monitoring-error" role="alert" className="mt-2 text-xs text-red-700">
                            {errors.enabled}
                        </p>
                    )}
                </section>
            )}

            {can_manage && (
                <section aria-labelledby="company" className="mb-6 rounded-xl border border-slate-200 bg-white p-6">
                    <h2 id="company" className="mb-4 text-base font-semibold text-slate-900">
                        Dados da empresa
                    </h2>
                    <Form
                        action={base}
                        method="put"
                        options={{ preserveScroll: true }}
                        className="grid gap-3 md:grid-cols-3"
                        noValidate
                    >
                        {({ errors, processing }) => (
                            <>
                                <Field id="company-legal_name" label="Razão social" error={errors.legal_name}>
                                    <input
                                        id="company-legal_name"
                                        name="legal_name"
                                        defaultValue={client.legal_name}
                                        aria-invalid={Boolean(errors.legal_name)}
                                        aria-describedby={describedBy('company-legal_name', errors.legal_name)}
                                        className={controlClass}
                                    />
                                </Field>
                                <Field id="company-legal_nature" label="Natureza jurídica" error={errors.legal_nature}>
                                    <select
                                        id="company-legal_nature"
                                        name="legal_nature"
                                        defaultValue={client.legal_nature}
                                        aria-invalid={Boolean(errors.legal_nature)}
                                        aria-describedby={describedBy('company-legal_nature', errors.legal_nature)}
                                        className={controlClass}
                                    >
                                        <option value="private">Pessoa jurídica de direito privado</option>
                                        <option value="public">Pessoa jurídica de direito público</option>
                                    </select>
                                </Field>
                                <Field
                                    id="company-contract_ended_on"
                                    label="Término do contrato"
                                    error={errors.contract_ended_on}
                                    hint="Ao informar, as credenciais são apagadas e o monitoramento é desligado."
                                >
                                    <input
                                        id="company-contract_ended_on"
                                        name="contract_ended_on"
                                        type="date"
                                        defaultValue={client.contract_ended_on ?? ''}
                                        aria-invalid={Boolean(errors.contract_ended_on)}
                                        aria-describedby={describedBy(
                                            'company-contract_ended_on',
                                            errors.contract_ended_on,
                                            'hint',
                                        )}
                                        className={controlClass}
                                    />
                                </Field>
                                <div className="md:col-span-3">
                                    <button type="submit" disabled={processing} className={buttonClass.secondary}>
                                        Salvar dados
                                    </button>
                                </div>
                            </>
                        )}
                    </Form>
                </section>
            )}

            <section aria-labelledby="communications" className="rounded-xl border border-slate-200 bg-white p-6">
                <h2 id="communications" className="mb-4 text-base font-semibold text-slate-900">
                    Comunicações
                </h2>
                <CommunicationsTable
                    rows={communications}
                    caption={`Comunicações de ${client.legal_name}`}
                    showClient={false}
                />
            </section>
        </ErpLayout>
    );
}
