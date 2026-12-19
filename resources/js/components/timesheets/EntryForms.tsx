import { Form } from '@inertiajs/react';
import { useState } from 'react';

import { Button, Card, CardTitle, FormField, Input, Select, Textarea } from '../ui';

export type CaseOption = { id: number; title: string };
export type TimeEntry = {
    id: number;
    legal_case_id: number;
    case_title: string;
    worked_on: string;
    minutes: number;
    description: string;
    billable: boolean;
    status: string;
    rate_cents?: string | null;
    amount_cents?: string | null;
};

export const tallControl = 'h-12 text-base';

export function formatMinutes(minutes: number): string {
    return `${Math.floor(minutes / 60)}h${String(minutes % 60).padStart(2, '0')}`;
}

export function BillableField({ initialValue }: { initialValue: boolean }) {
    const [billable, setBillable] = useState(initialValue);

    return (
        <label className="flex min-h-12 items-center gap-2 text-sm text-foreground">
            <input type="hidden" name="billable" value={String(billable)} />
            <input
                type="checkbox"
                className="ax-focus-ring size-4 accent-primary"
                checked={billable}
                onChange={(event) => setBillable(event.target.checked)}
            />
            Faturável
        </label>
    );
}

function CaseOptions({ cases }: { cases: CaseOption[] }) {
    return (
        <>
            {cases.map((item) => (
                <option key={item.id} value={item.id}>
                    {item.title}
                </option>
            ))}
        </>
    );
}

export function ReportPicker({ cases }: { cases: CaseOption[] }) {
    return (
        <Card as="section" aria-labelledby="report-heading" className="p-5">
            <CardTitle as="h2" id="report-heading">
                Relatório do cliente
            </CardTitle>
            <Form
                action="/erp/horas/relatorio"
                method="get"
                aria-label="Selecionar processo para o relatório"
                className="mt-3 flex flex-wrap items-end gap-3"
            >
                <FormField label="Processo">
                    <Select name="case_id" required defaultValue={cases[0].id}>
                        <CaseOptions cases={cases} />
                    </Select>
                </FormField>
                <Button type="submit" size="lg">
                    Abrir relatório
                </Button>
            </Form>
        </Card>
    );
}

function NewEntryFields({ cases }: { cases: CaseOption[] }) {
    return (
        <>
            <FormField label="Processo">
                <Select name="legal_case_id" required defaultValue="">
                    <option value="" disabled>
                        Selecione
                    </option>
                    <CaseOptions cases={cases} />
                </Select>
            </FormField>
            <FormField label="Data">
                <Input className={tallControl} type="date" name="worked_on" required />
            </FormField>
            <FormField label="Duração" hint="Informe horas e minutos ou o total em minutos.">
                <Input
                    className={tallControl}
                    name="duration"
                    inputMode="text"
                    placeholder="1h30, 1:30 ou 90"
                    required
                />
            </FormField>
            <div className="self-end">
                <BillableField initialValue />
            </div>
            <FormField label="Descrição da atividade" className="sm:col-span-2">
                <Textarea className="text-base" name="description" maxLength={500} required rows={3} />
            </FormField>
        </>
    );
}

export function NewEntryForm({ cases }: { cases: CaseOption[] }) {
    return (
        <Card as="section" aria-labelledby="entry-heading" className="p-5">
            <CardTitle as="h2" id="entry-heading">
                Registrar atividade
            </CardTitle>
            <Form
                action="/erp/horas"
                method="post"
                aria-label="Registrar atividade"
                className="mt-4 grid gap-4 sm:grid-cols-2"
            >
                <NewEntryFields cases={cases} />
                <div className="sm:col-span-2">
                    <Button type="submit" size="lg">
                        Salvar rascunho
                    </Button>
                </div>
            </Form>
        </Card>
    );
}

function EditEntryFields({ entry }: { entry: TimeEntry }) {
    return (
        <>
            <FormField label="Data">
                <Input className={tallControl} type="date" name="worked_on" defaultValue={entry.worked_on} required />
            </FormField>
            <FormField label="Duração">
                <Input
                    className={tallControl}
                    name="duration"
                    defaultValue={`${Math.floor(entry.minutes / 60)}:${String(entry.minutes % 60).padStart(2, '0')}`}
                    required
                />
            </FormField>
            <FormField label="Descrição">
                <Textarea
                    className="text-base"
                    name="description"
                    defaultValue={entry.description}
                    maxLength={500}
                    required
                    rows={3}
                />
            </FormField>
        </>
    );
}

export function EditEntryForm({ entry }: { entry: TimeEntry }) {
    return (
        <details>
            <summary className="ax-focus-ring min-h-12 cursor-pointer rounded-control py-3 text-primary underline">
                Editar
            </summary>
            <Form
                action={`/erp/horas/${entry.id}`}
                method="put"
                aria-label={`Editar atividade ${entry.id}`}
                className="mt-2 grid min-w-56 gap-2"
            >
                <EditEntryFields entry={entry} />
                <BillableField initialValue={entry.billable} />
                <Button type="submit" size="lg">
                    Salvar alterações
                </Button>
            </Form>
        </details>
    );
}
