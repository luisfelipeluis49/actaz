import { Head, Link } from '@inertiajs/react';
import ErpLayout from '../../../layouts/ErpLayout';
import { securityText } from '../../../i18n/security';

interface PostureCheck {
    key: string;
    label: string;
    ok: boolean;
    detail: string;
}

interface Props {
    checks: PostureCheck[];
    open_incidents: number;
    review_pending: boolean;
    gov_needs_review: boolean;
}

export default function SecurityPosture({ checks }: Props) {
    return (
        <ErpLayout title={securityText.securityPostureTitle}>
            <Head title={securityText.securityPostureTitle} />
            <div className="max-w-3xl space-y-4 rounded-xl border border-slate-200 bg-white p-6">
                <div className="flex items-center justify-between">
                    <h2 className="text-lg font-semibold text-slate-900">Checklist de postura de segurança</h2>
                    <Link href="/adm/seguranca" className="text-sm font-medium text-slate-700 hover:underline">
                        Configurar política
                    </Link>
                </div>
                <ul className="divide-y divide-slate-100">
                    {checks.map((c) => (
                        <li key={c.key} className="flex items-start justify-between gap-4 py-3">
                            <div>
                                <p className="text-sm font-medium text-slate-900">{c.label}</p>
                                <p className="text-xs text-slate-600">{c.detail}</p>
                            </div>
                            <span
                                className={`rounded-full px-2.5 py-0.5 text-xs font-medium ${
                                    c.ok ? 'bg-emerald-100 text-emerald-800' : 'bg-amber-100 text-amber-800'
                                }`}
                            >
                                {c.ok ? 'Conforme' : 'Atenção'}
                            </span>
                        </li>
                    ))}
                </ul>
            </div>
        </ErpLayout>
    );
}
