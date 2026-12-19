import { Head, Link, router, usePage } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { Notice } from '../../../components/law/tools/Notice';
import { xsrfToken } from '../../../components/law/tools/templates/shared';
import {
    Button,
    Input,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../../components/ui';
import { documentTemplatesPtBR as t } from '../../../i18n/document-templates';
import ErpLayout from '../../../layouts/ErpLayout';

interface PreviewField {
    name: string;
    label: string;
    value: string | null;
    status: string;
}

interface Props {
    firm: { id: number; name: string };
    template_id: number;
    template_name: string;
    document_type: string;
    version_number: number;
    fields: PreviewField[];
    missing: string[];
    case_visible: boolean;
    legal_case_id: number | null;
    contact_id: number | null;
    request_id: string;
}

function useGenerate(props: Props) {
    const [manual, setManual] = useState<Record<string, string>>({});
    const [busy, setBusy] = useState(false);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        setBusy(true);
        const missingSet = new Set(props.missing);
        const values = Object.fromEntries(
            Object.entries(manual).filter(([name, value]) => missingSet.has(name) && value.trim() !== ''),
        );
        router.post(
            `/erp/juridico/modelos/${props.template_id}/gerar`,
            {
                request_id: props.request_id,
                legal_case_id: props.legal_case_id,
                contact_id: props.contact_id,
                values_json: JSON.stringify(values),
            },
            { headers: { 'X-XSRF-TOKEN': xsrfToken() }, onFinish: () => setBusy(false) },
        );
    };
    return { manual, setManual, busy, submit };
}

function PageHeader({ props }: { props: Props }) {
    return (
        <header className="mb-6">
            <p className="text-sm text-foreground-muted">
                <Link href="/erp/juridico/modelos" className="ax-focus-ring rounded-control underline">
                    {t.generate.back}
                </Link>
            </p>
            <h1 className="mt-2 font-serif text-2xl text-foreground">{props.template_name}</h1>
            <p className="mt-1 text-sm text-foreground-muted">
                {t.generate.description} Versão {props.version_number}.
            </p>
            {!props.case_visible && props.legal_case_id !== null && (
                <p className="mt-2 text-sm text-warning-emphasis">{t.generate.caseHidden}</p>
            )}
            <p className="mt-1 text-xs text-foreground-muted">{t.generate.sealedNote}</p>
        </header>
    );
}

type FieldTableProps = {
    fields: PreviewField[];
    manual: Record<string, string>;
    onChange: (name: string, value: string) => void;
};

function FieldRow({ field, manual, onChange }: Omit<FieldTableProps, 'fields'> & { field: PreviewField }) {
    return (
        <TableRow>
            <TableCell className="py-2">{field.label}</TableCell>
            <TableCell className="py-2">
                {field.status === 'ausente' ? (
                    <Input
                        aria-label={field.label}
                        placeholder={t.generate.manualPlaceholder}
                        maxLength={2000}
                        value={manual[field.name] ?? ''}
                        onChange={(event) => onChange(field.name, event.target.value)}
                    />
                ) : (
                    <span className="whitespace-pre-wrap">{field.value ?? '—'}</span>
                )}
            </TableCell>
            <TableCell className="py-2">{t.generate.status[field.status] ?? field.status}</TableCell>
        </TableRow>
    );
}

function FieldTable({ fields, manual, onChange }: FieldTableProps) {
    return (
        <Table caption={t.generate.missingTitle} captionHidden>
            <TableHead>
                <tr>
                    <TableHeaderCell>{t.generate.missingTitle}</TableHeaderCell>
                    <TableHeaderCell>{t.generate.valueHeader}</TableHeaderCell>
                    <TableHeaderCell>{t.generate.statusHeader}</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {fields.map((field) => (
                    <FieldRow key={field.name} field={field} manual={manual} onChange={onChange} />
                ))}
            </TableBody>
        </Table>
    );
}

export default function DocumentTemplateGenerate(props: Props) {
    const { errors: pageErrors } = usePage<{ errors?: Record<string, string> }>().props;
    const { manual, setManual, busy, submit } = useGenerate(props);
    return (
        <ErpLayout firmName={props.firm.name} title={t.generate.title}>
            <Head title={`${t.generate.title} — ActaZ`} />
            <PageHeader props={props} />
            {pageErrors &&
                Object.values(pageErrors).map((message) => (
                    <Notice key={message} tone="danger" role="alert" className="mb-4">
                        {message}
                    </Notice>
                ))}
            <form onSubmit={submit} className="space-y-6">
                <FieldTable
                    fields={props.fields}
                    manual={manual}
                    onChange={(name, value) => setManual({ ...manual, [name]: value })}
                />
                <Button type="submit" disabled={busy}>
                    {t.generate.submit}
                </Button>
            </form>
        </ErpLayout>
    );
}
