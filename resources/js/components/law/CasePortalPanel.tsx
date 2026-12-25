import { type InertiaFormProps, useForm } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useState } from 'react';

import { Reveal, Swap } from '@/components/motion';
import { Badge, Button, cn, FormField, Notice, Section, Textarea } from '@/components/ui';

import { whatsappLevelNote } from '../../i18n/case-access';
import { portalStrings } from '../../i18n/portal';
import { unreadableText } from '../../i18n/unreadable';
import CheckLine from './cases/CheckLine';
import FormFromButton, { FormEnd } from './cases/FormFromButton';
import MoreButton from './cases/MoreButton';
import { DeadlinePortalRowItem, PublicationPortalRowItem, RequirementPortalRowItem } from './cases/PortalRows';

const t = portalStrings.erp;

export interface PortalPublicationRow {
    id: number;
    availability_date: string;
    document_type: string | null;
    portal_visible: boolean;
    portal_summary: string | null;
    portal_summary_approved_at: string | null;
}

export interface PortalDeadlineRow {
    id: number;
    title: string;
    fatal_deadline: string;
    portal_visible: boolean;
    /** Its publication was moved and nobody checked it yet: the portal does not show it (#519). */
    portal_held: boolean;
}

export interface PortalRequirementRow {
    id: number;
    label: string;
    portal_requested?: boolean;
    portal_instruction?: string | null;
    portal_due_on?: string | null;
    portal_client_message?: string | null;
}

interface Props {
    caseId: number;
    isSealed: boolean;
    canManagePortal: boolean;
    portalEnabled: boolean;
    portalStatusSummary: string | null;
    /** The stored summary cannot be opened: the client sees none (#519). */
    summaryUnreadable: boolean;
    deadlines: PortalDeadlineRow[];
    publications: PortalPublicationRow[];
    requirements: PortalRequirementRow[];
}

type PortalData = { portal_enabled: boolean; portal_status_summary: string };

function PortalFields({ form, unreadable }: { form: InertiaFormProps<PortalData>; unreadable: boolean }) {
    const { data, setData, errors } = form;
    return (
        <>
            <CheckLine
                checked={data.portal_enabled}
                onChange={(value) => setData('portal_enabled', value)}
                hint={whatsappLevelNote}
            >
                {t.caseEnabledLabel}
            </CheckLine>
            {errors.portal_enabled && (
                <Notice tone="danger" role="alert">
                    {errors.portal_enabled}
                </Notice>
            )}
            <FormField
                id="portal-status-summary"
                label="Como está o processo, em palavras simples"
                hint={
                    unreadable ? unreadableText.fieldHint : 'É a primeira coisa que o cliente lê ao abrir o processo.'
                }
                error={errors.portal_status_summary}
            >
                <Textarea
                    rows={3}
                    maxLength={1000}
                    value={data.portal_status_summary}
                    onChange={(event) => setData('portal_status_summary', event.target.value)}
                />
            </FormField>
        </>
    );
}

function CasePortalForm({
    caseId,
    portalEnabled,
    portalStatusSummary,
    summaryUnreadable,
    onDone,
}: Pick<Props, 'caseId' | 'portalEnabled' | 'portalStatusSummary' | 'summaryUnreadable'> & { onDone: () => void }) {
    const form = useForm<PortalData>({
        portal_enabled: portalEnabled,
        portal_status_summary: portalStatusSummary ?? '',
    });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.put(`/erp/juridico/cases/${caseId}/portal`, {
            preserveScroll: true,
            onSuccess: onDone,
        });
    };
    return (
        <form onSubmit={submit} className="space-y-4">
            <PortalFields form={form} unreadable={summaryUnreadable} />
            <FormEnd onCancel={onDone}>
                <Button type="submit" size="sm" loading={form.processing} loadingLabel="Salvando…">
                    {t.saveButton}
                </Button>
            </FormEnd>
        </form>
    );
}

/** Whether the client follows the case, and the words they read first. */
function PortalState({ enabled, summary }: { enabled: boolean; summary: string | null }) {
    return (
        <>
            <p className="flex flex-wrap items-center gap-2.5 text-foreground">
                <Badge tone={enabled ? 'success' : 'neutral'} dot>
                    <Swap value={enabled}>{enabled ? 'Ligado' : 'Desligado'}</Swap>
                </Badge>
                {enabled ? 'O cliente acompanha este processo pelo portal.' : 'O cliente não vê este processo.'}
            </p>
            {summary && <p className="mt-2 max-w-[75ch] leading-relaxed whitespace-pre-line">{summary}</p>}
        </>
    );
}

function PortalGroup({
    title,
    shown,
    className,
    children,
}: {
    title: string;
    /** How many of them the client sees. */
    shown: string;
    className?: string;
    children: ReactNode;
}) {
    return (
        <div className={cn('min-w-0', className)}>
            <h3 className="flex flex-wrap items-baseline justify-between gap-x-4 border-b border-border pb-2 text-[0.8125rem] font-semibold text-foreground">
                {title}
                <span className="font-normal text-foreground-muted">{shown}</span>
            </h3>
            <ul className="divide-y divide-border">{children}</ul>
        </div>
    );
}

const howMany = (count: number, total: number, none: string) => (count === 0 ? none : `${count} de ${total}`);

/** What the client can see of the case, one by one. */
function PortalLists({ caseId, deadlines, publications, requirements }: Props) {
    const visible = (rows: { portal_visible: boolean; portal_held?: boolean }[]) =>
        howMany(
            rows.filter(({ portal_visible, portal_held }) => portal_visible && !portal_held).length,
            rows.length,
            'nenhum visível',
        );
    const asked = requirements.filter(({ portal_requested }) => portal_requested).length;
    return (
        <div className="grid items-start gap-6 @4xl:grid-cols-2">
            {deadlines.length > 0 && (
                <PortalGroup title="Prazos" shown={visible(deadlines)}>
                    {deadlines.map((deadline) => (
                        <DeadlinePortalRowItem key={deadline.id} caseId={caseId} deadline={deadline} />
                    ))}
                </PortalGroup>
            )}
            {publications.length > 0 && (
                <PortalGroup title="Andamentos" shown={visible(publications)} className="@4xl:row-span-2">
                    {publications.map((pub) => (
                        <PublicationPortalRowItem key={pub.id} caseId={caseId} pub={pub} />
                    ))}
                </PortalGroup>
            )}
            {requirements.length > 0 && (
                <PortalGroup
                    title="Documentos pedidos ao cliente"
                    shown={howMany(asked, requirements.length, 'nenhum pedido')}
                >
                    {requirements.map((req) => (
                        <RequirementPortalRowItem key={req.id} caseId={caseId} req={req} />
                    ))}
                </PortalGroup>
            )}
        </div>
    );
}

/** With the portal off the lists have no effect yet, so they wait behind a button. */
function PreparedLists(props: Props) {
    const [open, setOpen] = useState(false);
    if (props.deadlines.length + props.publications.length + props.requirements.length === 0) return null;
    return (
        <div>
            <MoreButton open={open} onToggle={() => setOpen(!open)}>
                {open ? 'Ocultar o que o cliente verá' : 'Preparar o que o cliente verá'}
            </MoreButton>
            {open && (
                <Reveal className="pt-4">
                    <PortalLists {...props} />
                </Reveal>
            )}
        </div>
    );
}

function PortalManager(props: Props) {
    const { caseId, portalEnabled, portalStatusSummary, summaryUnreadable } = props;
    return (
        <div className="@container space-y-6">
            <FormFromButton
                button="Configurar portal"
                form={(close) => (
                    <CasePortalForm
                        caseId={caseId}
                        portalEnabled={portalEnabled}
                        portalStatusSummary={portalStatusSummary}
                        summaryUnreadable={summaryUnreadable}
                        onDone={close}
                    />
                )}
            >
                <PortalState
                    enabled={portalEnabled}
                    summary={summaryUnreadable ? unreadableText.placeholder : portalStatusSummary}
                />
            </FormFromButton>
            {portalEnabled ? <PortalLists {...props} /> : <PreparedLists {...props} />}
        </div>
    );
}

function PanelBody(props: Props) {
    if (props.isSealed) return <Notice tone="warning">{t.caseSealedWarning}</Notice>;
    if (props.canManagePortal) return <PortalManager {...props} />;
    return (
        <div className="text-sm text-foreground-muted">
            <PortalState enabled={props.portalEnabled} summary={null} />
        </div>
    );
}

export default function CasePortalPanel(props: Props) {
    return (
        <Section title={t.caseTitle} id="case-portal-heading">
            <PanelBody {...props} />
        </Section>
    );
}
