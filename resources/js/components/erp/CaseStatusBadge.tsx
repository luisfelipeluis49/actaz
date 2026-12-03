import { caseStatusLabels, labelFor } from '../../i18n/cases';

const colors: Record<string, string> = {
    active: 'bg-emerald-100 text-emerald-800',
    suspended: 'bg-amber-100 text-amber-800',
    closed: 'bg-slate-200 text-slate-700',
    archived: 'bg-slate-100 text-slate-600',
};

export default function CaseStatusBadge({ status }: { status: string }) {
    return (
        <span
            className={`inline-flex rounded-full px-2.5 py-0.5 text-xs font-medium ${colors[status] ?? 'bg-slate-100 text-slate-700'}`}
        >
            {labelFor(caseStatusLabels, status)}
        </span>
    );
}
