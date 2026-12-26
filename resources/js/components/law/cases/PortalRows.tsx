import { Link, router, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { Badge, Button, DateBlock, FormField, Input, Notice, Textarea } from '@/components/ui';

import { formatIsoDateBR } from '../../../i18n/cases';
import { portalStrings } from '../../../i18n/portal';
import { hintFor, unreadableText } from '../../../i18n/unreadable';
import { linkClass } from '../../deadlines/surface';
import type { PortalDeadlineRow, PortalPublicationRow, PortalRequirementRow } from '../CasePortalPanel';
import CheckLine from './CheckLine';
import DateRow from './DateRow';
import FormFromButton, { FormEnd } from './FormFromButton';

const t = portalStrings.erp;

const VisibleBadge = () => <Badge tone="success">Visível ao cliente</Badge>;

/** The client does not see it until somebody confirms that it belongs to this case (#519). */
function HeldNote({ id }: { id: number }) {
    return (
        <span className="block">
            Publicação movida para outro processo.{' '}
            <Link href={`/erp/juridico/prazos/${id}`} className={linkClass}>
                Conferir o prazo
            </Link>
        </span>
    );
}

function useVisibility(caseId: number, { id, portal_visible }: PortalDeadlineRow) {
    const [saving, setSaving] = useState(false);
    const toggle = () =>
        router.put(
            `/erp/juridico/cases/${caseId}/prazos/${id}/portal`,
            { portal_visible: !portal_visible },
            { preserveScroll: true, onStart: () => setSaving(true), onFinish: () => setSaving(false) },
        );
    return { saving, toggle };
}

/** A held deadline that the firm had not shown cannot be shown now. */
function DeadlineEnd({ caseId, deadline }: { caseId: number; deadline: PortalDeadlineRow }) {
    const { portal_visible, portal_held } = deadline;
    const { saving, toggle } = useVisibility(caseId, deadline);
    return (
        <>
            {portal_visible && !portal_held && <VisibleBadge />}
            {portal_visible && portal_held && <Badge tone="warning">Retido no portal</Badge>}
            {(portal_visible || !portal_held) && (
                <Button variant="secondary" size="sm" onClick={toggle} loading={saving} loadingLabel="Salvando…">
                    {portal_visible ? t.hideFromPortal : t.showInPortal}
                </Button>
            )}
        </>
    );
}

/** One deadline of the case, shown to or hidden from the client. */
export function DeadlinePortalRowItem({ caseId, deadline }: { caseId: number; deadline: PortalDeadlineRow }) {
    const { id, title, fatal_deadline, portal_held } = deadline;
    return (
        <DateRow
            date={fatal_deadline}
            title={title}
            detail={
                <>
                    <span className="tabular-nums">Fatal {formatIsoDateBR(fatal_deadline)}</span>
                    {portal_held && <HeldNote id={id} />}
                </>
            }
            end={<DeadlineEnd caseId={caseId} deadline={deadline} />}
        />
    );
}

function PublicationForm({ caseId, pub, onDone }: { caseId: number; pub: PortalPublicationRow; onDone: () => void }) {
    const form = useForm({
        portal_visible: pub.portal_visible,
        portal_summary: pub.portal_summary ?? '',
    });
    const { data, setData, errors, processing } = form;
    const save = (event: FormEvent) => {
        event.preventDefault();
        form.put(`/erp/juridico/cases/${caseId}/publicacoes/${pub.id}/portal`, {
            preserveScroll: true,
            onSuccess: onDone,
        });
    };
    return (
        <form onSubmit={save} className="space-y-4">
            <FormField
                label="Resumo para o cliente"
                hint={hintFor(pub.portal_summary_unreadable, 'Sem o resumo, o andamento não pode ser mostrado.')}
                error={errors.portal_summary ?? errors.portal_visible}
            >
                <Textarea
                    rows={3}
                    maxLength={2000}
                    value={data.portal_summary}
                    onChange={(event) => setData('portal_summary', event.target.value)}
                />
            </FormField>
            <CheckLine checked={data.portal_visible} onChange={(value) => setData('portal_visible', value)}>
                {t.showInPortal}
            </CheckLine>
            <FormEnd onCancel={onDone}>
                <Button type="submit" size="sm" loading={processing} loadingLabel="Salvando…">
                    {t.saveMovement}
                </Button>
            </FormEnd>
        </form>
    );
}

/** Visibility and client-facing summary of one publication on the client portal. */
export function PublicationPortalRowItem({ caseId, pub }: { caseId: number; pub: PortalPublicationRow }) {
    const { availability_date, document_type, portal_visible } = pub;
    const portal_summary = pub.portal_summary_unreadable ? unreadableText.placeholder : pub.portal_summary;
    return (
        <li className="py-3">
            <FormFromButton
                button={portal_summary ? 'Alterar resumo' : 'Escrever resumo'}
                label={`Resumo do andamento de ${formatIsoDateBR(availability_date)}`}
                form={(close) => <PublicationForm caseId={caseId} pub={pub} onDone={close} />}
            >
                <div className="flex items-start gap-3.5">
                    <span aria-hidden="true">
                        <DateBlock date={availability_date} />
                    </span>
                    <div className="min-w-0">
                        <p className="flex flex-wrap items-center gap-2 font-semibold text-foreground">
                            {document_type ?? 'Publicação'}
                            {portal_visible && <VisibleBadge />}
                        </p>
                        <p className="mt-0.5 text-xs tabular-nums">
                            Disponibilizada em {formatIsoDateBR(availability_date)}
                        </p>
                        {portal_summary && (
                            <p className="mt-1.5 max-w-[75ch] leading-relaxed whitespace-pre-line text-foreground">
                                {portal_summary}
                            </p>
                        )}
                    </div>
                </div>
            </FormFromButton>
        </li>
    );
}

type RequestData = {
    portal_requested: boolean;
    portal_instruction: string;
    portal_due_on: string;
    portal_client_message: string;
};

function useRequestForm(caseId: number, req: PortalRequirementRow, onDone: () => void) {
    const form = useForm<RequestData>({
        portal_requested: Boolean(req.portal_requested),
        portal_instruction: req.portal_instruction ?? '',
        portal_due_on: req.portal_due_on ?? '',
        portal_client_message: req.portal_client_message ?? '',
    });
    const save = (event: FormEvent) => {
        event.preventDefault();
        form.transform((data) => ({
            portal_requested: data.portal_requested,
            portal_instruction: data.portal_instruction || null,
            portal_due_on: data.portal_due_on || null,
            portal_client_message: data.portal_client_message || null,
        }));
        form.put(`/erp/juridico/processos/${caseId}/documentos-exigidos/${req.id}/portal`, {
            preserveScroll: true,
            onSuccess: onDone,
        });
    };
    return { form, save };
}

type RequestFieldsProps = Pick<ReturnType<typeof useRequestForm>, 'form'> & { req: PortalRequirementRow };

function AdjustmentField({ form: { data, setData, errors }, req }: RequestFieldsProps) {
    return (
        <FormField
            label="Se o documento precisar de ajuste (opcional)"
            hint={hintFor(
                req.portal_client_message_unreadable,
                'O cliente lê isto quando o documento enviado é recusado ou precisa de atenção.',
            )}
            error={errors.portal_client_message}
            className="col-span-full"
        >
            <Input
                maxLength={1000}
                value={data.portal_client_message}
                onChange={(event) => setData('portal_client_message', event.target.value)}
            />
        </FormField>
    );
}

function RequestFields({ form, req }: RequestFieldsProps) {
    const { data, setData, errors } = form;
    return (
        <div className="grid gap-4 @2xl:grid-cols-[1fr_12rem]">
            <FormField
                label="O que o cliente precisa enviar"
                hint={hintFor(
                    req.portal_instruction_unreadable,
                    'Por exemplo: frente e verso, em PDF ou foto legível.',
                )}
                error={errors.portal_instruction}
            >
                <Input
                    maxLength={1000}
                    value={data.portal_instruction}
                    onChange={(event) => setData('portal_instruction', event.target.value)}
                />
            </FormField>
            <FormField label="Até quando (opcional)" error={errors.portal_due_on}>
                <Input
                    type="date"
                    value={data.portal_due_on}
                    onChange={(event) => setData('portal_due_on', event.target.value)}
                />
            </FormField>
            <AdjustmentField form={form} req={req} />
        </div>
    );
}

function RequestForm({ caseId, req, onDone }: { caseId: number; req: PortalRequirementRow; onDone: () => void }) {
    const { form, save } = useRequestForm(caseId, req, onDone);
    const { data, setData, errors, processing } = form;
    return (
        <form onSubmit={save} className="@container space-y-4">
            <CheckLine
                checked={data.portal_requested}
                onChange={(value) => setData('portal_requested', value)}
                hint="Quem tem acesso ao portal recebe um e-mail assim que o pedido é feito."
            >
                {t.requestFromClient}
            </CheckLine>
            {errors.portal_requested && (
                <Notice tone="danger" role="alert">
                    {errors.portal_requested}
                </Notice>
            )}
            <RequestFields form={form} req={req} />
            <FormEnd onCancel={onDone}>
                <Button type="submit" size="sm" loading={processing} loadingLabel="Salvando…">
                    {t.saveRequest}
                </Button>
            </FormEnd>
        </form>
    );
}

/** Asks the client, through the portal, for one required document (#29). */
export function RequirementPortalRowItem({ caseId, req }: { caseId: number; req: PortalRequirementRow }) {
    const { label, portal_requested, portal_due_on } = req;
    const portal_instruction = req.portal_instruction_unreadable ? unreadableText.placeholder : req.portal_instruction;
    return (
        <li className="py-3">
            <FormFromButton
                button={portal_requested ? 'Alterar pedido' : 'Pedir ao cliente'}
                label={`Pedido ao cliente: ${label}`}
                form={(close) => <RequestForm caseId={caseId} req={req} onDone={close} />}
            >
                <p className="flex flex-wrap items-center gap-2 font-semibold text-foreground">
                    {label}
                    {portal_requested && <Badge tone="info">Pedido ao cliente</Badge>}
                </p>
                {portal_requested && (portal_due_on || portal_instruction) && (
                    <p className="mt-0.5 text-xs">
                        {[portal_due_on && `Até ${formatIsoDateBR(portal_due_on)}`, portal_instruction]
                            .filter(Boolean)
                            .join(' · ')}
                    </p>
                )}
            </FormFromButton>
        </li>
    );
}
