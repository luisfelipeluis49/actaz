import { Head, Link, router, usePage } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { documentTemplatesPtBR as t } from '../../../i18n/document-templates';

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

const inputClass =
    'w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700';
const buttonClass =
    'rounded-lg bg-indigo-700 px-4 py-2 text-sm font-semibold text-white hover:bg-indigo-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700 disabled:cursor-not-allowed disabled:opacity-60';

function xsrfToken() {
    const cookie = document.cookie.split('; ').find((item) => item.startsWith('XSRF-TOKEN='));
    return cookie ? decodeURIComponent(cookie.slice('XSRF-TOKEN='.length)) : '';
}

export default function DocumentTemplateGenerate({
    firm,
    template_id,
    template_name,
    version_number,
    fields,
    missing,
    case_visible,
    legal_case_id,
    contact_id,
    request_id,
}: Props) {
    const { errors: pageErrors } = usePage<{ errors?: Record<string, string> }>().props;
    const [manual, setManual] = useState<Record<string, string>>({});
    const [busy, setBusy] = useState(false);
    const missingSet = new Set(missing);

    const submit = (event: FormEvent) => {
        event.preventDefault();
        setBusy(true);
        const values = Object.fromEntries(
            Object.entries(manual).filter(([name, value]) => missingSet.has(name) && value.trim() !== ''),
        );
        router.post(
            `/erp/juridico/modelos/${template_id}/gerar`,
            {
                request_id,
                legal_case_id,
                contact_id,
                values_json: JSON.stringify(values),
            },
            {
                headers: { 'X-XSRF-TOKEN': xsrfToken() },
                onFinish: () => setBusy(false),
            },
        );
    };

    return (
        <ErpLayout firmName={firm.name} title={t.generate.title}>
            <Head title={`${t.generate.title} — ActaZ`} />

            <header className="mb-6">
                <p className="text-sm text-slate-600">
                    <Link href="/erp/juridico/modelos" className="underline">
                        {t.generate.back}
                    </Link>
                </p>
                <h1 className="mt-2 text-2xl font-semibold text-slate-900">{template_name}</h1>
                <p className="mt-1 text-sm text-slate-600">
                    {t.generate.description} Versão {version_number}.
                </p>
                {!case_visible && legal_case_id !== null && (
                    <p className="mt-2 text-sm text-amber-900">{t.generate.caseHidden}</p>
                )}
                <p className="mt-1 text-xs text-slate-500">{t.generate.sealedNote}</p>
            </header>

            {pageErrors &&
                Object.values(pageErrors).map((message) => (
                    <div
                        key={message}
                        role="alert"
                        className="mb-4 rounded-lg border border-rose-300 bg-rose-50 px-4 py-3 text-sm text-rose-900"
                    >
                        {message}
                    </div>
                ))}

            <form onSubmit={submit} className="space-y-6">
                <table className="w-full border-collapse text-left text-sm">
                    <thead>
                        <tr className="border-b border-slate-300">
                            <th scope="col" className="py-2 pr-3 font-semibold text-slate-900">
                                {t.generate.missingTitle}
                            </th>
                            <th scope="col" className="py-2 pr-3 font-semibold text-slate-900">
                                {t.generate.valueHeader}
                            </th>
                            <th scope="col" className="py-2 font-semibold text-slate-900">
                                {t.generate.statusHeader}
                            </th>
                        </tr>
                    </thead>
                    <tbody>
                        {fields.map((field) => (
                            <tr key={field.name} className="border-b border-slate-200 align-top">
                                <td className="py-2 pr-3 text-slate-800">{field.label}</td>
                                <td className="py-2 pr-3">
                                    {field.status === 'ausente' ? (
                                        <input
                                            className={inputClass}
                                            aria-label={field.label}
                                            placeholder={t.generate.manualPlaceholder}
                                            maxLength={2000}
                                            value={manual[field.name] ?? ''}
                                            onChange={(event) =>
                                                setManual({ ...manual, [field.name]: event.target.value })
                                            }
                                        />
                                    ) : (
                                        <span className="whitespace-pre-wrap text-slate-900">{field.value ?? '—'}</span>
                                    )}
                                </td>
                                <td className="py-2 text-slate-700">
                                    {t.generate.status[field.status] ?? field.status}
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>

                <button type="submit" className={buttonClass} disabled={busy}>
                    {t.generate.submit}
                </button>
            </form>
        </ErpLayout>
    );
}
