import { Form, Head, Link, router, usePage } from '@inertiajs/react';
import { useState, type ReactNode } from 'react';

import { buttonClass, controlClass, describedBy, Field, Modal } from '../../../../components/agenda/ui';
import {
    ALERT,
    label,
    NATURE,
    OUTCOME,
    PORTAL_STATUS,
    Toast,
    type CommunicationRow,
} from '../../../../components/domicilio/shared';
import { formatIsoDateBR, formatTimestampBR } from '../../../../i18n/cases';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    communication: CommunicationRow;
    client: {
        id: number;
        legal_name: string;
        cnpj: string;
        legal_nature: string;
    };
    details: {
        intimation_kind: string | null;
        personal: boolean | null;
        term_length: number | null;
        term_unit: string | null;
        portal_ciencia_on: string | null;
        djen_publication_id: number | null;
    };
    content: { links: string[]; additional_links: string[] } | null;
    deadline: { id: number; title: string; fatal_deadline: string } | null;
    confirmation_text: string;
    open_blockers: string[];
    cases: { id: number; title: string }[];
    publications: { id: number; availability_date: string; tribunal: string }[];
    can_work: boolean;
}

function Row({ term, children }: { term: string; children: ReactNode }) {
    return (
        <div className="grid grid-cols-3 gap-2 py-1.5">
            <dt className="text-slate-500">{term}</dt>
            <dd className="col-span-2 text-slate-900">{children}</dd>
        </div>
    );
}

/** One Domicílio communication: metadata, linking, "Abrir teor" behind a blocking confirmation (J3), J4 task. */
export default function DomicilioCommunication({
    firm,
    communication: c,
    client,
    details,
    content,
    deadline,
    confirmation_text,
    open_blockers,
    cases,
    publications,
    can_work,
}: Props) {
    const [confirming, setConfirming] = useState(false);
    const [processing, setProcessing] = useState(false);
    const errors = usePage<{ errors: Record<string, string> }>().props.errors ?? {};
    const term =
        details.term_length && details.term_unit
            ? `${details.term_length} ${details.term_unit === 'DIAS' ? 'dias' : details.term_unit.toLowerCase()}`
            : 'Não informado pelo tribunal';

    const open = () => {
        setProcessing(true);
        router.post(
            `/erp/juridico/domicilio/comunicacoes/${c.id}/abertura`,
            { confirmed: true },
            {
                preserveScroll: true,
                onFinish: () => {
                    setProcessing(false);
                    setConfirming(false);
                },
            },
        );
    };

    return (
        <ErpLayout firmName={firm.name} title={`${c.type_label} — ${client.legal_name}`}>
            <Head title={`${c.type_label} — Domicílio — ActaZ`} />
            <Toast />

            <p className="mb-4 text-sm">
                <Link
                    href={`/erp/juridico/domicilio/${client.id}`}
                    className="text-indigo-700 underline-offset-2 hover:underline"
                >
                    ← {client.legal_name}
                </Link>
            </p>

            {c.alert_kind && (
                <div
                    role="alert"
                    className="mb-6 rounded-lg border border-red-300 bg-red-50 px-4 py-3 text-sm text-red-900"
                >
                    <p className="font-semibold">Alerta crítico</p>
                    <p>{label(ALERT, c.alert_kind)}</p>
                    {c.alert_kind === 'citation_not_confirmed' && (
                        <p className="mt-2">
                            Tarefa sugerida: “Documentar justa causa para a não confirmação da citação eletrônica (art.
                            246, § 1º-B, CPC)”
                            {c.suggested_task_due_on && `, até ${formatIsoDateBR(c.suggested_task_due_on)}`}.
                            {c.task_id
                                ? ' Tarefa criada.'
                                : can_work && (
                                      <button
                                          type="button"
                                          className={`${buttonClass.small} ml-2`}
                                          onClick={() =>
                                              router.post(
                                                  `/erp/juridico/domicilio/comunicacoes/${c.id}/tarefa`,
                                                  {},
                                                  { preserveScroll: true },
                                              )
                                          }
                                      >
                                          Criar tarefa
                                      </button>
                                  )}
                        </p>
                    )}
                    {errors.task && <p className="mt-2 text-xs">{errors.task}</p>}
                </div>
            )}

            <section aria-labelledby="details" className="mb-6 rounded-xl border border-slate-200 bg-white p-6">
                <h2 id="details" className="mb-3 text-base font-semibold text-slate-900">
                    Dados da comunicação
                </h2>
                <dl className="divide-y divide-slate-100 text-sm">
                    <Row term="Empresa">
                        {client.legal_name} · CNPJ {client.cnpj} · {label(NATURE, client.legal_nature)}
                    </Row>
                    <Row term="Processo">
                        {c.case_number}
                        {c.legal_case_id && c.case_title && (
                            <>
                                {' · '}
                                <Link
                                    href={`/erp/juridico/cases/${c.legal_case_id}`}
                                    className="text-indigo-700 underline"
                                >
                                    {c.case_title}
                                </Link>
                            </>
                        )}
                    </Row>
                    <Row term="Órgão">{[c.court_name, c.court_unit].filter(Boolean).join(' · ') || '—'}</Row>
                    <Row term="Enviada em">{formatIsoDateBR(c.sent_on)}</Row>
                    <Row term="Prazo para ciência">{c.ciencia_due_on ? formatIsoDateBR(c.ciencia_due_on) : '—'}</Row>
                    <Row term="Situação no Domicílio">
                        {label(PORTAL_STATUS, c.portal_status)}
                        {details.portal_ciencia_on && ` em ${formatIsoDateBR(details.portal_ciencia_on)}`}
                    </Row>
                    <Row term="Prazo indicado">{term}</Row>
                    <Row term="Acompanhamento">{label(OUTCOME, c.outcome)}</Row>
                    {deadline && (
                        <Row term="Prazo criado">
                            <Link href={`/erp/juridico/prazos/${deadline.id}`} className="text-indigo-700 underline">
                                {deadline.title}
                            </Link>{' '}
                            · fatal em {formatIsoDateBR(deadline.fatal_deadline)}
                        </Row>
                    )}
                    {c.opened_at && <Row term="Aberta em">{formatTimestampBR(c.opened_at)}</Row>}
                </dl>
            </section>

            {content && (
                <section aria-labelledby="content" className="mb-6 rounded-xl border border-slate-200 bg-white p-6">
                    <h2 id="content" className="mb-3 text-base font-semibold text-slate-900">
                        Documentos
                    </h2>
                    <ul className="list-inside list-disc text-sm">
                        {[...content.links, ...content.additional_links].map((link, i) => (
                            <li key={link}>
                                <a
                                    href={link}
                                    target="_blank"
                                    rel="noreferrer noopener"
                                    className="text-indigo-700 underline"
                                >
                                    Documento {i + 1}
                                </a>
                            </li>
                        ))}
                    </ul>
                </section>
            )}

            {!c.opened_at && (
                <section aria-labelledby="open" className="mb-6 rounded-xl border border-slate-200 bg-white p-6">
                    <h2 id="open" className="mb-2 text-base font-semibold text-slate-900">
                        Abrir teor
                    </h2>
                    <p className="mb-3 text-sm text-slate-600">
                        Abrir o teor registra ciência oficial em nome da empresa e inicia o prazo processual.
                    </p>
                    {open_blockers.length > 0 ? (
                        <ul className="list-inside list-disc text-sm text-slate-700" aria-label="Impedimentos">
                            {open_blockers.map((b) => (
                                <li key={b}>{b}</li>
                            ))}
                        </ul>
                    ) : (
                        <button type="button" className={buttonClass.danger} onClick={() => setConfirming(true)}>
                            Abrir teor da comunicação
                        </button>
                    )}
                    {errors.confirmed && (
                        <p role="alert" className="mt-2 text-sm text-red-700">
                            {errors.confirmed}
                        </p>
                    )}
                    <Modal
                        open={confirming}
                        titleId="open-confirm-title"
                        title="Confirmar ciência"
                        onClose={() => setConfirming(false)}
                    >
                        <p className="text-sm text-slate-900" id="open-confirm-text">
                            {confirmation_text}
                        </p>
                        <div className="flex justify-end gap-2">
                            <button
                                type="button"
                                className={buttonClass.secondary}
                                onClick={() => setConfirming(false)}
                            >
                                Cancelar
                            </button>
                            <button
                                type="button"
                                className={buttonClass.danger}
                                disabled={processing}
                                aria-describedby="open-confirm-text"
                                onClick={open}
                            >
                                {processing ? 'Abrindo…' : 'Confirmo: abrir e registrar ciência'}
                            </button>
                        </div>
                    </Modal>
                </section>
            )}

            {can_work && (
                <section aria-labelledby="link" className="rounded-xl border border-slate-200 bg-white p-6">
                    <h2 id="link" className="mb-4 text-base font-semibold text-slate-900">
                        Vincular a processo
                    </h2>
                    <Form
                        action={`/erp/juridico/domicilio/comunicacoes/${c.id}`}
                        method="put"
                        options={{ preserveScroll: true }}
                        className="grid gap-3 md:grid-cols-3"
                        noValidate
                    >
                        {({ errors: formErrors, processing: saving }) => (
                            <>
                                <Field id="link-legal_case_id" label="Processo" error={formErrors.legal_case_id}>
                                    <select
                                        id="link-legal_case_id"
                                        name="legal_case_id"
                                        defaultValue={c.legal_case_id ?? ''}
                                        aria-invalid={Boolean(formErrors.legal_case_id)}
                                        aria-describedby={describedBy('link-legal_case_id', formErrors.legal_case_id)}
                                        className={controlClass}
                                    >
                                        <option value="">Selecione</option>
                                        {cases.map((option) => (
                                            <option key={option.id} value={option.id}>
                                                {option.title}
                                            </option>
                                        ))}
                                    </select>
                                </Field>
                                <Field
                                    id="link-djen_publication_id"
                                    label="Mesmo ato publicado no DJEN"
                                    error={formErrors.djen_publication_id}
                                    hint="Opcional. Vale a data que vencer primeiro."
                                >
                                    <select
                                        id="link-djen_publication_id"
                                        name="djen_publication_id"
                                        defaultValue={details.djen_publication_id ?? ''}
                                        aria-invalid={Boolean(formErrors.djen_publication_id)}
                                        aria-describedby={describedBy(
                                            'link-djen_publication_id',
                                            formErrors.djen_publication_id,
                                            'hint',
                                        )}
                                        className={controlClass}
                                    >
                                        <option value="">Nenhuma</option>
                                        {publications.map((p) => (
                                            <option key={p.id} value={p.id}>
                                                {formatIsoDateBR(p.availability_date)} · {p.tribunal}
                                            </option>
                                        ))}
                                    </select>
                                </Field>
                                <div className="flex items-end">
                                    <button type="submit" disabled={saving} className={buttonClass.secondary}>
                                        Vincular
                                    </button>
                                </div>
                            </>
                        )}
                    </Form>
                </section>
            )}
        </ErpLayout>
    );
}
