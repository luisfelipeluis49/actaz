import { Form, Link, router } from '@inertiajs/react';
import { useState, type ReactNode } from 'react';

import { formatIsoDateBR, formatTimestampBR } from '../../i18n/cases';
import { unreadableText } from '../../i18n/unreadable';
import { linkClass, Notice, SectionCard } from '../deadlines/surface';
import { useSubmitOnce } from '../law/useSubmitOnce';
import { Button, Dialog, FormField, Select } from '../ui';
import { ALERT, type CommunicationRow, label, NATURE, OUTCOME, PORTAL_STATUS } from './shared';

/** Sections of one Domicílio communication (#82): alert (J4), metadata, documents, "Abrir teor" (J3), linking. */

export interface CommunicationDetails {
    intimation_kind: string | null;
    personal: boolean | null;
    term_length: number | null;
    term_unit: string | null;
    portal_ciencia_on: string | null;
    djen_publication_id: number | null;
}

export interface CompanySummary {
    id: number;
    legal_name: string;
    cnpj: string;
    legal_nature: string;
}

function CreateTaskButton({ id }: { id: number }) {
    return (
        <Button
            size="sm"
            variant="secondary"
            className="ml-2"
            onClick={() =>
                router.post(`/erp/juridico/domicilio/comunicacoes/${id}/tarefa`, {}, { preserveScroll: true })
            }
        >
            Criar tarefa
        </Button>
    );
}

export function AlertBanner({ c, canWork, taskError }: { c: CommunicationRow; canWork: boolean; taskError?: string }) {
    if (!c.alert_kind) {
        return null;
    }
    return (
        <Notice tone="danger" role="alert" className="mb-6">
            <p className="font-semibold">Alerta crítico</p>
            <p>{label(ALERT, c.alert_kind)}</p>
            {c.alert_kind === 'citation_not_confirmed' && (
                <p className="mt-2">
                    Tarefa sugerida: “Documentar justa causa para a não confirmação da citação eletrônica (art. 246, §
                    1º-B, CPC)”
                    {c.suggested_task_due_on && `, até ${formatIsoDateBR(c.suggested_task_due_on)}`}.
                    {c.task_id ? ' Tarefa criada.' : canWork && <CreateTaskButton id={c.id} />}
                </p>
            )}
            {taskError && <p className="mt-2 text-xs">{taskError}</p>}
        </Notice>
    );
}

function Row({ term, children }: { term: string; children: ReactNode }) {
    return (
        <div className="grid grid-cols-3 gap-2 py-1.5">
            <dt className="text-foreground-muted">{term}</dt>
            <dd className="col-span-2 text-foreground">{children}</dd>
        </div>
    );
}

function termText(details: CommunicationDetails) {
    return details.term_length && details.term_unit
        ? `${details.term_length} ${details.term_unit === 'DIAS' ? 'dias' : details.term_unit.toLowerCase()}`
        : 'Não informado pelo tribunal';
}

function CaseRow({ c }: { c: CommunicationRow }) {
    return (
        <Row term="Processo">
            <span className="tabular-nums">{c.case_number}</span>
            {c.legal_case_id && c.case_title && (
                <>
                    {' · '}
                    <Link href={`/erp/juridico/cases/${c.legal_case_id}`} className={linkClass}>
                        {c.case_title}
                    </Link>
                </>
            )}
        </Row>
    );
}

export type LinkedDeadline = { id: number; title: string; fatal_deadline: string; cancelled: boolean };

type DetailsProps = {
    c: CommunicationRow;
    client: CompanySummary;
    details: CommunicationDetails;
    deadline: LinkedDeadline | null;
};

export function DetailsSection({ c, client, details, deadline }: DetailsProps) {
    return (
        <SectionCard id="details" title="Dados da comunicação" className="mb-6">
            <dl className="divide-y divide-border text-sm">
                <Row term="Empresa">
                    {client.legal_name} · CNPJ {client.cnpj} · {label(NATURE, client.legal_nature)}
                </Row>
                <CaseRow c={c} />
                <Row term="Órgão">{[c.court_name, c.court_unit].filter(Boolean).join(' · ') || '—'}</Row>
                <Row term="Enviada em">{formatIsoDateBR(c.sent_on)}</Row>
                <Row term="Prazo para ciência">{c.ciencia_due_on ? formatIsoDateBR(c.ciencia_due_on) : '—'}</Row>
                <Row term="Situação no Domicílio">
                    {label(PORTAL_STATUS, c.portal_status)}
                    {details.portal_ciencia_on && ` em ${formatIsoDateBR(details.portal_ciencia_on)}`}
                </Row>
                <Row term="Prazo indicado">{termText(details)}</Row>
                <Row term="Acompanhamento">{label(OUTCOME, c.outcome)}</Row>
                {deadline && (
                    <Row term="Prazo">
                        <Link href={`/erp/juridico/prazos/${deadline.id}`} className={linkClass}>
                            {deadline.title}
                        </Link>{' '}
                        {deadline.cancelled
                            ? '· cancelado: não há prazo em aberto para esta comunicação'
                            : `· fatal em ${formatIsoDateBR(deadline.fatal_deadline)}`}
                    </Row>
                )}
                {c.opened_at && <Row term="Aberta em">{formatTimestampBR(c.opened_at)}</Row>}
            </dl>
        </SectionCard>
    );
}

export function DocumentsSection({ content }: { content: { links: string[]; additional_links: string[] } }) {
    return (
        <SectionCard id="content" title="Documentos" className="mb-6">
            <ul className="list-inside list-disc text-sm text-foreground">
                {[...content.links, ...content.additional_links].map((link, i) => (
                    <li key={link}>
                        <a href={link} target="_blank" rel="noreferrer noopener" className={linkClass}>
                            Documento {i + 1}
                        </a>
                    </li>
                ))}
            </ul>
        </SectionCard>
    );
}

/** The communication was opened and its links are stored, but no key opens them (#519). */
export function UnreadableDocuments() {
    return (
        <SectionCard id="content" title="Documentos" className="mb-6">
            <p className="text-sm text-foreground">{unreadableText.placeholder}</p>
        </SectionCard>
    );
}

function useOpenCommunication(id: number) {
    const [confirming, setConfirming] = useState(false);
    const { submitting: processing, start, finish } = useSubmitOnce();
    const open = () => {
        if (!start()) return;
        router.post(
            `/erp/juridico/domicilio/comunicacoes/${id}/abertura`,
            { confirmed: true },
            {
                preserveScroll: true,
                onFinish: () => {
                    finish();
                    setConfirming(false);
                },
            },
        );
    };
    return { confirming, setConfirming, processing, open };
}

function ConfirmOpenDialog({ o, text }: { o: ReturnType<typeof useOpenCommunication>; text: string }) {
    const footer = (
        <>
            <Button variant="secondary" onClick={() => o.setConfirming(false)}>
                Cancelar
            </Button>
            <Button variant="danger" disabled={o.processing} aria-describedby="open-confirm-text" onClick={o.open}>
                {o.processing ? 'Abrindo…' : 'Confirmo: abrir e registrar ciência'}
            </Button>
        </>
    );
    return (
        <Dialog open={o.confirming} title="Confirmar ciência" onClose={() => o.setConfirming(false)} footer={footer}>
            <p className="text-sm text-foreground" id="open-confirm-text">
                {text}
            </p>
        </Dialog>
    );
}

export function OpenSection({
    id,
    blockers,
    confirmationText,
    error,
}: {
    id: number;
    blockers: string[];
    confirmationText: string;
    error?: string;
}) {
    const o = useOpenCommunication(id);
    return (
        <SectionCard id="open" title="Abrir teor" className="mb-6">
            <p className="mb-3 text-sm text-foreground-muted">
                Abrir o teor registra ciência oficial em nome da empresa e inicia o prazo processual.
            </p>
            {blockers.length > 0 ? (
                <ul className="list-inside list-disc text-sm text-foreground" aria-label="Impedimentos">
                    {blockers.map((b) => (
                        <li key={b}>{b}</li>
                    ))}
                </ul>
            ) : (
                <Button variant="danger" onClick={() => o.setConfirming(true)}>
                    Abrir teor da comunicação
                </Button>
            )}
            {error && (
                <p role="alert" className="mt-2 text-sm font-medium text-danger">
                    {error}
                </p>
            )}
            <ConfirmOpenDialog o={o} text={confirmationText} />
        </SectionCard>
    );
}

type LinkProps = {
    c: CommunicationRow;
    djenPublicationId: number | null;
    cases: { id: number; title: string }[];
    publications: { id: number; availability_date: string; tribunal: string }[];
};

function LinkFields({
    c,
    djenPublicationId,
    cases,
    publications,
    errors,
}: LinkProps & { errors: Record<string, string> }) {
    return (
        <>
            <FormField id="link-legal_case_id" label="Processo" error={errors.legal_case_id}>
                <Select name="legal_case_id" defaultValue={c.legal_case_id ?? ''} placeholder="Selecione">
                    {cases.map((option) => (
                        <option key={option.id} value={option.id}>
                            {option.title}
                        </option>
                    ))}
                </Select>
            </FormField>
            <FormField
                id="link-djen_publication_id"
                label="Mesmo ato publicado no DJEN"
                error={errors.djen_publication_id}
                hint="Opcional. Vale a data que vencer primeiro."
            >
                <Select name="djen_publication_id" defaultValue={djenPublicationId ?? ''} placeholder="Nenhuma">
                    {publications.map((p) => (
                        <option key={p.id} value={p.id}>
                            {formatIsoDateBR(p.availability_date)} · {p.tribunal}
                        </option>
                    ))}
                </Select>
            </FormField>
        </>
    );
}

export function LinkSection(props: LinkProps) {
    return (
        <SectionCard id="link" title="Vincular a processo">
            <Form
                action={`/erp/juridico/domicilio/comunicacoes/${props.c.id}`}
                method="put"
                options={{ preserveScroll: true }}
                className="grid gap-3 md:grid-cols-3"
                noValidate
            >
                {({ errors, processing }) => (
                    <>
                        <LinkFields {...props} errors={errors} />
                        <div className="flex items-end">
                            <Button type="submit" variant="secondary" disabled={processing}>
                                Vincular
                            </Button>
                        </div>
                    </>
                )}
            </Form>
        </SectionCard>
    );
}
