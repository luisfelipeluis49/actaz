import { Head, Link } from '@inertiajs/react';

import { DateFields, ScopeFields, SourceFields, TypeFields } from '../../../../components/calendar/EntryFields';
import { CivilHolidayField, OutageFieldset } from '../../../../components/calendar/EntryOptionFields';
import {
    type CalendarEntryRow,
    type CourtOption,
    formatPeriod,
    STATUS_LABEL,
} from '../../../../components/calendar/types';
import {
    type EntryForm,
    type EntryFormMode,
    bindText,
    useEntryForm,
} from '../../../../components/calendar/useEntryForm';
import { LeadLink } from '../../../../components/deadlines/surface';
import { Reveal } from '../../../../components/motion';
import { Button, Card, FormField, Input, Notice, Section, Textarea } from '../../../../components/ui';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    mode: EntryFormMode;
    entry: CalendarEntryRow | null;
    history: CalendarEntryRow[];
    courts: CourtOption[];
}

const TITLES: Record<EntryFormMode, string> = {
    create: 'Nova entrada do calendário',
    edit: 'Revisar entrada do calendário',
    approve: 'Aprovar sugestão para o escritório',
};

function ApproveWarning() {
    return (
        <Notice tone="warning">
            Confira na fonte o alcance (tribunal, comarca ou varas específicas), o tipo e os autos afetados antes de
            aprovar. Uma suspensão aplicada a mais unidades do que o ato prevê deixa o prazo calculado mais tarde que o
            real. A aprovação vale só para este escritório.
        </Notice>
    );
}

function FormFooter({ mode, processing }: { mode: EntryFormMode; processing: boolean }) {
    const backHref = mode === 'approve' ? '/erp/juridico/calendario/sugestoes' : '/erp/juridico/calendario';
    return (
        <>
            <p className="text-xs text-foreground-muted">
                Ao salvar, a entrada vale imediatamente para o escritório. Prazos abertos afetados não são alterados: o
                novo prazo fatal aparece em Prazos para ser aceito ou descartado.
            </p>
            <div className="flex items-center gap-3">
                <Button type="submit" disabled={processing}>
                    {mode === 'approve' ? 'Aprovar para o escritório' : 'Salvar'}
                </Button>
                <Link
                    href={backHref}
                    className="ax-focus-ring rounded-control text-sm text-foreground-muted hover:underline"
                >
                    Cancelar
                </Link>
            </div>
        </>
    );
}

function ChangeReasonField({ form }: { form: EntryForm }) {
    return (
        <FormField id="change_reason" label="Motivo da revisão" error={form.errors.change_reason}>
            <Textarea rows={3} maxLength={1000} required {...bindText(form, 'change_reason')} />
        </FormField>
    );
}

function EntryFormCard({ mode, entry, courts }: Pick<Props, 'mode' | 'entry' | 'courts'>) {
    const { form, intraday, outage, outageExtends, submit } = useEntryForm(mode, entry);
    return (
        <Card as="section" className="p-6 lg:col-span-2">
            <form onSubmit={submit} noValidate className="space-y-5">
                {mode === 'approve' && <ApproveWarning />}
                <FormField id="title" label="Descrição" error={form.errors.title}>
                    <Input maxLength={500} required {...bindText(form, 'title')} />
                </FormField>
                <TypeFields form={form} />
                <ScopeFields form={form} courts={courts} />
                <DateFields form={form} intraday={intraday} />
                {form.data.entry_type === 'holiday' && (
                    <Reveal>
                        <CivilHolidayField form={form} />
                    </Reveal>
                )}
                {outage && (
                    <Reveal>
                        <OutageFieldset form={form} outageExtends={outageExtends} />
                    </Reveal>
                )}
                <SourceFields form={form} />
                {mode === 'edit' && <ChangeReasonField form={form} />}
                <FormFooter mode={mode} processing={form.processing} />
            </form>
        </Card>
    );
}

function RevisionHistory({ history }: { history: CalendarEntryRow[] }) {
    return (
        <Section id="history-title" title="Revisões" className="self-start">
            <ol className="space-y-3 text-sm">
                {history.map((revision) => (
                    <li key={revision.id} className="border-b border-border pb-3 last:border-0">
                        <p className="font-medium text-foreground">
                            Revisão {revision.revision} · {STATUS_LABEL[revision.status].label}
                        </p>
                        <p className="text-foreground">
                            {formatPeriod(revision)} — {revision.title}
                        </p>
                        {revision.change_reason && (
                            <p className="text-xs text-foreground-muted">Motivo: {revision.change_reason}</p>
                        )}
                    </li>
                ))}
            </ol>
        </Section>
    );
}

function BackToList({ mode }: { mode: EntryFormMode }) {
    return mode === 'approve' ? (
        <LeadLink href="/erp/juridico/calendario/sugestoes">‹ Voltar às sugestões</LeadLink>
    ) : (
        <LeadLink href="/erp/juridico/calendario">‹ Voltar ao calendário</LeadLink>
    );
}

export default function CalendarForm({ firm, mode, entry, history, courts }: Props) {
    return (
        <ErpLayout firmName={firm.name} title={TITLES[mode]} lead={<BackToList mode={mode} />}>
            <Head title={`${TITLES[mode]} — ActaZ`} />
            <div className="grid gap-8 lg:grid-cols-3">
                <EntryFormCard mode={mode} entry={entry} courts={courts} />
                {history.length > 0 && <RevisionHistory history={history} />}
            </div>
        </ErpLayout>
    );
}
