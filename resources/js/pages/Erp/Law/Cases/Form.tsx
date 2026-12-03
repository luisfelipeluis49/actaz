import { Form, Head, Link } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';
import {
    brazilianStates,
    caseInstanceLabels,
    casePhaseLabels,
    caseStatusLabels,
    caseTypeLabels,
} from '../../../../i18n/cases';
import ErpLayout from '../../../../layouts/ErpLayout';

interface CaseView {
    id: number;
    case_type: string;
    title: string;
    status: string;
    case_number: string | null;
    court: string | null;
    court_unit: string | null;
    district: string | null;
    state: string | null;
    instance: string | null;
    phase: string | null;
    practice_area: string | null;
    subject: string | null;
    opposing_party: string | null;
    cause_value: string | null;
    opened_on: string | null;
    closed_on: string | null;
    description: string | null;
    contact_id: number | null;
    responsible_user_id: number | null;
    is_sealed: boolean;
}

interface Props {
    firm: { id: number; name: string };
    legal_case: CaseView | null;
    clients: { id: number; name: string }[];
    members: { id: number; name: string }[];
    practice_areas: { value: string; label: string }[];
    can_manage_sealed: boolean;
}

const controlClass =
    'w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm focus:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 aria-[invalid=true]:border-red-500';

interface ControlProps {
    id: string;
    name: string;
    'aria-invalid': boolean;
    'aria-describedby': string | undefined;
    className: string;
}

interface FieldProps {
    name: string;
    label: string;
    error?: string;
    hint?: string;
    required?: boolean;
    className?: string;
    children: (props: ControlProps) => ReactNode;
}

function Field({ name, label, error, hint, required, className, children }: FieldProps) {
    const id = `case-${name}`;
    const describedBy = [hint ? `${id}-hint` : null, error ? `${id}-error` : null].filter(Boolean).join(' ');

    return (
        <div className={className}>
            <label htmlFor={id} className="mb-1 block text-sm font-medium text-slate-700">
                {label}
                {required && (
                    <span className="text-red-600" aria-hidden="true">
                        {' '}
                        *
                    </span>
                )}
            </label>
            {children({
                id,
                name,
                'aria-invalid': Boolean(error),
                'aria-describedby': describedBy || undefined,
                className: controlClass,
            })}
            {hint && (
                <p id={`${id}-hint`} className="mt-1 text-xs text-slate-500">
                    {hint}
                </p>
            )}
            {error && (
                <p id={`${id}-error`} className="mt-1 text-xs text-red-600">
                    {error}
                </p>
            )}
        </div>
    );
}

function Options({ labels }: { labels: Record<string, string> }) {
    return (
        <>
            {Object.entries(labels).map(([value, label]) => (
                <option key={value} value={value}>
                    {label}
                </option>
            ))}
        </>
    );
}

export default function CaseForm({ firm, legal_case, clients, members, practice_areas, can_manage_sealed }: Props) {
    const editing = legal_case !== null;
    const [caseType, setCaseType] = useState(legal_case?.case_type ?? 'judicial');
    const judicial = caseType === 'judicial';
    const title = editing ? 'Editar caso' : 'Novo caso';
    const cancelHref = editing ? `/erp/juridico/cases/${legal_case.id}` : '/erp/juridico/processos';

    return (
        <ErpLayout firmName={firm.name} title={title}>
            <Head title={`${title} — ActaZ`} />

            <Form
                action={editing ? `/erp/juridico/cases/${legal_case.id}` : '/erp/juridico/processos'}
                method={editing ? 'put' : 'post'}
                className="max-w-4xl space-y-6"
                noValidate
            >
                {({ errors, processing }) => (
                    <>
                        {Object.keys(errors).length > 0 && (
                            <div
                                role="alert"
                                className="rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-800"
                            >
                                Revise os campos destacados antes de salvar.
                            </div>
                        )}

                        <fieldset className="rounded-xl border border-slate-200 bg-white p-6">
                            <legend className="px-1 text-sm font-semibold text-slate-900">Identificação</legend>
                            <div className="grid gap-4 md:grid-cols-2">
                                <Field name="case_type" label="Tipo do caso" error={errors.case_type} required>
                                    {(props) => (
                                        <select
                                            {...props}
                                            value={caseType}
                                            onChange={(event) => setCaseType(event.target.value)}
                                        >
                                            <Options labels={caseTypeLabels} />
                                        </select>
                                    )}
                                </Field>
                                <Field name="status" label="Situação" error={errors.status} required>
                                    {(props) => (
                                        <select {...props} defaultValue={legal_case?.status ?? 'active'}>
                                            <Options labels={caseStatusLabels} />
                                        </select>
                                    )}
                                </Field>
                                <Field
                                    name="title"
                                    label="Título"
                                    error={errors.title}
                                    required
                                    className="md:col-span-2"
                                >
                                    {(props) => (
                                        <input
                                            {...props}
                                            type="text"
                                            maxLength={255}
                                            defaultValue={legal_case?.title ?? ''}
                                        />
                                    )}
                                </Field>
                                {judicial ? (
                                    <Field
                                        name="case_number"
                                        label="Número CNJ"
                                        error={errors.case_number}
                                        hint="Formato NNNNNNN-DD.AAAA.J.TR.OOOO. Deixe em branco se o processo ainda não foi distribuído."
                                        className="md:col-span-2"
                                    >
                                        {(props) => (
                                            <input
                                                {...props}
                                                type="text"
                                                inputMode="numeric"
                                                autoComplete="off"
                                                placeholder="0000000-00.0000.0.00.0000"
                                                defaultValue={legal_case?.case_number ?? ''}
                                            />
                                        )}
                                    </Field>
                                ) : (
                                    <Field
                                        name="subject"
                                        label="Assunto"
                                        error={errors.subject}
                                        hint="Ex.: negociação contratual, consultoria, procedimento administrativo."
                                        required
                                        className="md:col-span-2"
                                    >
                                        {(props) => (
                                            <input
                                                {...props}
                                                type="text"
                                                maxLength={255}
                                                defaultValue={legal_case?.subject ?? ''}
                                            />
                                        )}
                                    </Field>
                                )}
                                <Field name="practice_area" label="Área de atuação" error={errors.practice_area}>
                                    {(props) => (
                                        <select {...props} defaultValue={legal_case?.practice_area ?? ''}>
                                            <option value="">Não informada</option>
                                            {practice_areas.map((area) => (
                                                <option key={area.value} value={area.value}>
                                                    {area.label}
                                                </option>
                                            ))}
                                        </select>
                                    )}
                                </Field>
                                <Field
                                    name="responsible_user_id"
                                    label="Responsável"
                                    error={errors.responsible_user_id}
                                >
                                    {(props) => (
                                        <select {...props} defaultValue={legal_case?.responsible_user_id ?? ''}>
                                            <option value="">Sem responsável</option>
                                            {members.map((member) => (
                                                <option key={member.id} value={member.id}>
                                                    {member.name}
                                                </option>
                                            ))}
                                        </select>
                                    )}
                                </Field>
                            </div>
                        </fieldset>

                        {judicial && (
                            <fieldset className="rounded-xl border border-slate-200 bg-white p-6">
                                <legend className="px-1 text-sm font-semibold text-slate-900">Juízo</legend>
                                <div className="grid gap-4 md:grid-cols-2">
                                    <Field name="court" label="Tribunal" error={errors.court}>
                                        {(props) => (
                                            <input
                                                {...props}
                                                type="text"
                                                placeholder="Ex.: TJSP"
                                                defaultValue={legal_case?.court ?? ''}
                                            />
                                        )}
                                    </Field>
                                    <Field name="court_unit" label="Vara / órgão julgador" error={errors.court_unit}>
                                        {(props) => (
                                            <input {...props} type="text" defaultValue={legal_case?.court_unit ?? ''} />
                                        )}
                                    </Field>
                                    <Field name="district" label="Comarca / foro" error={errors.district}>
                                        {(props) => (
                                            <input {...props} type="text" defaultValue={legal_case?.district ?? ''} />
                                        )}
                                    </Field>
                                    <Field name="state" label="UF" error={errors.state}>
                                        {(props) => (
                                            <select {...props} defaultValue={legal_case?.state ?? ''}>
                                                <option value="">Não informada</option>
                                                {brazilianStates.map((uf) => (
                                                    <option key={uf} value={uf}>
                                                        {uf}
                                                    </option>
                                                ))}
                                            </select>
                                        )}
                                    </Field>
                                    <Field name="instance" label="Instância" error={errors.instance}>
                                        {(props) => (
                                            <select {...props} defaultValue={legal_case?.instance ?? ''}>
                                                <option value="">Não informada</option>
                                                <Options labels={caseInstanceLabels} />
                                            </select>
                                        )}
                                    </Field>
                                    <Field name="phase" label="Fase" error={errors.phase}>
                                        {(props) => (
                                            <select {...props} defaultValue={legal_case?.phase ?? ''}>
                                                <option value="">Não informada</option>
                                                <Options labels={casePhaseLabels} />
                                            </select>
                                        )}
                                    </Field>
                                </div>
                            </fieldset>
                        )}

                        <fieldset className="rounded-xl border border-slate-200 bg-white p-6">
                            <legend className="px-1 text-sm font-semibold text-slate-900">Partes e valores</legend>
                            <div className="grid gap-4 md:grid-cols-2">
                                <Field name="contact_id" label="Cliente" error={errors.contact_id}>
                                    {(props) => (
                                        <select {...props} defaultValue={legal_case?.contact_id ?? ''}>
                                            <option value="">Não vinculado</option>
                                            {clients.map((client) => (
                                                <option key={client.id} value={client.id}>
                                                    {client.name}
                                                </option>
                                            ))}
                                        </select>
                                    )}
                                </Field>
                                <Field name="opposing_party" label="Parte contrária" error={errors.opposing_party}>
                                    {(props) => (
                                        <input {...props} type="text" defaultValue={legal_case?.opposing_party ?? ''} />
                                    )}
                                </Field>
                                <Field
                                    name="cause_value"
                                    label={judicial ? 'Valor da causa (R$)' : 'Valor envolvido (R$)'}
                                    error={errors.cause_value}
                                    hint="Use vírgula para os centavos, por exemplo 1.234,56."
                                >
                                    {(props) => (
                                        <input
                                            {...props}
                                            type="text"
                                            inputMode="decimal"
                                            defaultValue={legal_case?.cause_value ?? ''}
                                        />
                                    )}
                                </Field>
                                <Field name="opened_on" label="Data de abertura" error={errors.opened_on}>
                                    {(props) => (
                                        <input {...props} type="date" defaultValue={legal_case?.opened_on ?? ''} />
                                    )}
                                </Field>
                                <Field
                                    name="closed_on"
                                    label="Data de encerramento"
                                    error={errors.closed_on}
                                    hint="Preenchida automaticamente com a data de hoje ao encerrar ou arquivar sem data."
                                >
                                    {(props) => (
                                        <input {...props} type="date" defaultValue={legal_case?.closed_on ?? ''} />
                                    )}
                                </Field>
                                <Field
                                    name="description"
                                    label="Descrição / observações"
                                    error={errors.description}
                                    className="md:col-span-2"
                                >
                                    {(props) => (
                                        <textarea {...props} rows={5} defaultValue={legal_case?.description ?? ''} />
                                    )}
                                </Field>
                            </div>
                        </fieldset>

                        {can_manage_sealed && (
                            <fieldset className="rounded-xl border border-amber-200 bg-amber-50/40 p-6">
                                <legend className="px-1 text-sm font-semibold text-slate-900">Sigilo</legend>
                                <div className="flex items-start gap-3">
                                    {/* A sealed case is unsealed only by lifting the secrecy on the dossier (#105). */}
                                    {legal_case?.is_sealed && <input type="hidden" name="is_sealed" value="1" />}
                                    <input
                                        id="case-is_sealed"
                                        name={legal_case?.is_sealed ? undefined : 'is_sealed'}
                                        type="checkbox"
                                        value="1"
                                        defaultChecked={legal_case?.is_sealed ?? false}
                                        disabled={legal_case?.is_sealed ?? false}
                                        aria-describedby="case-is_sealed-hint"
                                        className="mt-1 h-4 w-4 rounded border-slate-300 focus-visible:ring-2 focus-visible:ring-slate-900"
                                    />
                                    <div>
                                        <label htmlFor="case-is_sealed" className="text-sm font-medium text-slate-900">
                                            Tramita em segredo de justiça (art. 189 do CPC)
                                        </label>
                                        <p id="case-is_sealed-hint" className="mt-1 text-xs text-slate-600">
                                            Somente os membros autorizados e os administradores do escritório verão este
                                            processo (sigilo estrito, ativado automaticamente). Ao marcar, você e o
                                            responsável são autorizados automaticamente, e título, número CNJ, assunto,
                                            parte contrária, descrição e publicações do processo passam a ser
                                            armazenados criptografados. O sigilo estrito pode ser relaxado no dossiê
                                            para incluir os sócios.
                                        </p>
                                        {legal_case?.is_sealed && (
                                            <p className="mt-1 text-xs font-medium text-slate-800">
                                                Para retirar o sigilo, registre o levantamento (data e decisão) no
                                                painel “Sigilo e credenciais” do dossiê e confirme a liberação.
                                            </p>
                                        )}
                                    </div>
                                </div>
                            </fieldset>
                        )}

                        <div className="flex gap-3">
                            <button
                                type="submit"
                                disabled={processing}
                                className="rounded-lg bg-slate-900 px-5 py-2.5 text-sm font-medium text-white hover:bg-slate-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900 disabled:opacity-50"
                            >
                                {processing ? 'Salvando…' : 'Salvar'}
                            </button>
                            <Link
                                href={cancelHref}
                                className="rounded-lg border border-slate-300 bg-white px-5 py-2.5 text-sm text-slate-700 hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900"
                            >
                                Cancelar
                            </Link>
                        </div>
                    </>
                )}
            </Form>
        </ErpLayout>
    );
}
