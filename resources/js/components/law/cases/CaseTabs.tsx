import { Link } from '@inertiajs/react';

import { cn } from '@/components/ui';

type Tab = 'processo' | 'despesas' | 'honorarios';

interface Props {
    caseId: number;
    current: Tab;
    showExpenses?: boolean;
    showFees?: boolean;
}

const tabClass = (active: boolean) =>
    cn(
        'ax-focus-ring border-b-2 px-4 py-3 text-sm whitespace-nowrap',
        active
            ? 'border-primary font-semibold text-foreground'
            : 'border-transparent text-foreground-muted hover:border-border-strong hover:text-foreground',
    );

/** Case sub-pages as links (Processo, Despesas, Honorários); the current one carries `aria-current="page"`. */
export default function CaseTabs({ caseId, current, showExpenses = false, showFees = false }: Props) {
    const base = `/erp/juridico/cases/${caseId}`;
    const link = (tab: Tab, href: string, label: string) => (
        <Link href={href} aria-current={current === tab ? 'page' : undefined} className={tabClass(current === tab)}>
            {label}
        </Link>
    );
    return (
        <nav aria-label="Abas do processo" className="mb-6 flex gap-2 overflow-x-auto border-b border-border">
            {link('processo', base, 'Processo')}
            {showExpenses && link('despesas', `${base}/despesas`, 'Despesas')}
            {showFees && link('honorarios', `${base}/honorarios`, 'Honorários')}
        </nav>
    );
}
